import { once } from 'node:events';
import net from 'node:net';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { startBrowserProxy } from './browserProxy';

const lookup = vi.hoisted(() => vi.fn());
vi.mock('node:dns/promises', () => ({ default: { lookup } }));

let proxy: Awaited<ReturnType<typeof startBrowserProxy>>;
let origin: net.Server;
const connect = (port: number) => net.createConnection({ host: '127.0.0.1', port });
const browser = () => connect(Number(new URL(proxy.server).port));

beforeEach(async () => {
  lookup.mockReset().mockResolvedValue([{ address: '8.8.8.8' }]);
  // Any permitted outbound dial goes to our loopback fixture, never a public server.
  origin = net.createServer().listen(0, '127.0.0.1');
  await once(origin, 'listening');
  vi.spyOn(net, 'connect').mockImplementation(() => connect((origin.address() as net.AddressInfo).port));
  proxy = await startBrowserProxy();
});

afterEach(async () => {
  await proxy.close();
  origin.close();
  vi.restoreAllMocks();
});

async function exchange(line: string, headers = 'Connection: close', head = '') {
  const socket = browser();
  let text = '';
  socket.setEncoding('utf8').on('data', (chunk) => { text += chunk; });
  socket.write(line + ' HTTP/1.1\r\nHost: ignored.example\r\n' + headers + '\r\n\r\n' + head);
  await once(socket, 'close');
  return text;
}

it.each([
  'GET /relative',
  'GET file:///etc/hosts',
  'GET http://user:secret@public.example/',
  'GET http://metadata.google.internal/',
  'GET http://169.254.169.254/',
  'GET http://168.63.129.16/',
  'GET http://0x7f000001/',
  'GET http://public.example:0/',
  'CONNECT malformed..example:443',
  'CONNECT public.example',
  'CONNECT public.example:65536',
  'CONNECT public.example:443/extra',
  'CONNECT postgres:5432',
  'CONNECT [::ffff:127.0.0.1]:80',
  'CONNECT [fec0::1]:443',
  'CONNECT [2002:7f00:1::]:443',
])('refuses %s before dialing', async (line) => {
  expect(await exchange(line)).toMatch(/^HTTP\/1\.1 (400|403) /);
  expect(net.connect).not.toHaveBeenCalled();
});

it('blocks its own listener, upgrades and non-public redirect targets', async () => {
  expect(await exchange('GET ' + proxy.server + '/')).toContain('403 Forbidden');
  expect(await exchange('GET http://public.example/', 'Connection: Upgrade\r\nUpgrade: websocket')).toBe('');
  lookup.mockResolvedValueOnce([{ address: '8.8.8.8' }, { address: 'fd00::123' }]).mockResolvedValueOnce([]);
  expect(await exchange('CONNECT redirect.example:443')).toContain('403 Forbidden');
  expect(await exchange('GET http://empty.example/')).toContain('403 Forbidden');
  expect(net.connect).not.toHaveBeenCalled();
});

it('forwards the redirect to Chromium and refuses the next hop when DNS resolves privately', async () => {
  origin.on('connection', (socket) => socket.once('data', () => {
    socket.end('HTTP/1.1 302 Found\r\nLocation: http://next.example/\r\nContent-Length: 0\r\n\r\n');
  }));
  const redirect = await exchange('GET http://public.example/');
  expect(redirect).toMatch(/^HTTP\/1\.1 302 /);
  const location = /location: (\S+)/i.exec(redirect)?.[1];
  expect(location).toBe('http://next.example/');
  lookup.mockResolvedValueOnce([{ address: '127.0.0.1' }]);
  expect(await exchange('GET ' + location)).toContain('403 Forbidden');
  expect(net.connect).toHaveBeenCalledTimes(1);
});

it('pins HTTP to the vetted address, rewrites Host and strips proxy and connection headers both ways', async () => {
  let received = '';
  origin.on('connection', (socket) => socket.once('data', (data) => {
    received = data.toString();
    socket.end('HTTP/1.1 200 OK\r\nConnection: close, X-Secret\r\nX-Secret: private\r\nProxy-Authenticate: private\r\nContent-Length: 2\r\n\r\nok');
  }));
  const reply = await exchange('GET http://public.example:8080/a?b=1', 'Connection: close, X-Secret\r\nX-Secret: private\r\nProxy-Authorization: private');
  expect(lookup).toHaveBeenCalledExactlyOnceWith('public.example', expect.objectContaining({ all: true }));
  expect(net.connect).toHaveBeenCalledExactlyOnceWith({ host: '8.8.8.8', port: 8080 });
  expect(received).toMatch(/^GET \/a\?b=1 HTTP\/1\.1/);
  expect(received).toMatch(/host: public\.example:8080/i);
  expect(received).not.toMatch(/private|ignored\.example/);
  expect(reply).toMatch(/^HTTP\/1\.1 200 OK/);
  expect(reply).not.toContain('private');
  expect(reply.endsWith('ok')).toBe(true);
});

it('preserves the CONNECT payload and rechecks DNS on each new tunnel', async () => {
  origin.on('connection', (socket) => socket.once('data', (data) => socket.end(data)));
  lookup.mockResolvedValueOnce([{ address: '2606:4700:4700::1111' }]).mockResolvedValueOnce([{ address: '10.0.0.1' }]);
  const line = 'CONNECT public.example:8443';
  expect(await exchange(line, 'Proxy-Authorization: private', 'hello')).toBe('HTTP/1.1 200 Connection Established\r\n\r\nhello');
  expect(await exchange(line)).toContain('403 Forbidden');
  expect(net.connect).toHaveBeenCalledExactlyOnceWith({ host: '2606:4700:4700::1111', port: 8443 });
});

it('closes a live tunnel when Chromium exits', async () => {
  const client = browser();
  const connected = once(origin, 'connection');
  client.write('CONNECT public.example:443 HTTP/1.1\r\nHost: public.example\r\n\r\n');
  const [upstream] = await connected;
  await once(client, 'data');
  const closed = Promise.all([once(client, 'close'), once(upstream, 'close')]);
  await proxy.close();
  await closed;
});
