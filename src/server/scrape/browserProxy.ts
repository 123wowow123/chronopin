// Playwright routes only see the first request of a redirect chain. Enforce the
// network policy where Chromium opens each connection, including CONNECT tunnels.
import dns from 'node:dns/promises';
import { once } from 'node:events';
import http from 'node:http';
import net from 'node:net';
import { isPrivateOrReservedIp, parseSafePublicUrl } from '../util/safeUrl';

const TIMEOUT = 30_000;
const special = new net.BlockList();
special.addAddress('168.63.129.16'); // Azure platform services
special.addSubnet('192.88.99.0', 24);
special.addSubnet('2001::', 23, 'ipv6'); // IETF protocol assignments, including Teredo
special.addSubnet('2002::', 16, 'ipv6'); // 6to4
special.addSubnet('3fff::', 20, 'ipv6'); // documentation

function allowed(address: string) {
  if (isPrivateOrReservedIp(address)) return false;
  if (net.isIPv4(address)) return !special.check(address);
  // Only 2000::/3 is allocated for IPv6 global unicast.
  return /^[23][\da-f]{3}:/i.test(address) && !special.check(address, 'ipv6');
}

async function destination(raw: string, tunnel: boolean) {
  const authority = tunnel ? raw : /^http:\/\/([^/?#]+)/i.exec(raw)?.[1];
  const match = /^(?:[a-z\d.-]+|\[[a-f\d:.]+\])(?::([1-9]\d{0,4}))?$/i.exec(authority ?? '');
  if (!match || (tunnel && !match[1]) || /[#\\\s]/.test(raw)) throw new Error('Invalid proxy target');
  const url = parseSafePublicUrl(tunnel ? 'https://' + raw : raw);
  const host = url.hostname.replace(/^\[|\]$/g, '');
  const literal = net.isIP(host);
  if (!literal && (host.length > 254 || host.replace(/\.$/, '').split('.').some((label) => !/^[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?$/i.test(label)))) {
    throw new Error('Invalid proxy hostname');
  }
  const addresses = literal ? [{ address: host }] : await dns.lookup(host, { all: true, order: 'ipv4first' });
  if (!addresses.length || !addresses.every(({ address }) => allowed(address))) throw new Error('Non-public proxy target');
  return { url, host: addresses[0].address, port: Number(url.port || (tunnel ? 443 : 80)) };
}

function endToEnd(headers: http.IncomingHttpHeaders) {
  const omit = new Set(['connection', 'keep-alive', 'te', 'trailer', 'transfer-encoding', 'upgrade']);
  const connections = [headers.connection, headers['proxy-connection']].join(',');
  for (const key of connections.split(',')) omit.add(key.trim().toLowerCase());
  return Object.fromEntries(Object.entries(headers).filter(([key]) => !omit.has(key) && !key.startsWith('proxy-')));
}

export async function startBrowserProxy(): Promise<{ server: string; close(): Promise<void> }> {
  const sockets = new Set<net.Socket>();
  function track(socket: net.Socket) {
    sockets.add(socket);
    socket.setTimeout(TIMEOUT, () => socket.destroy());
    socket.on('error', () => socket.destroy());
    socket.once('close', () => sockets.delete(socket));
    return socket;
  }

  // Use the numeric address checked above. Neither forwarding path resolves the name again.
  const dial = ({ host, port }: { host: string; port: number }) => track(net.connect({ host, port }));
  const proxy = http.createServer({ headersTimeout: 10_000, requestTimeout: TIMEOUT }, async (req, res) => {
    try {
      const target = await destination(req.url ?? '', false);
      if (res.destroyed || !proxy.listening) return;
      const { url } = target;
      const forward = http.request({
        createConnection: () => dial(target),
        method: req.method,
        path: url.pathname + url.search,
        headers: { ...endToEnd(req.headers), host: url.host },
      }, (reply) => {
        res.writeHead(reply.statusCode ?? 502, endToEnd(reply.headers));
        reply.on('error', () => res.destroy());
        reply.pipe(res);
      });
      forward.on('error', () => res.headersSent ? res.destroy() : res.writeHead(502).end());
      res.once('close', () => forward.destroy());
      req.pipe(forward);
    } catch {
      res.writeHead(403, { Connection: 'close' }).end();
    }
  });
  proxy.on('connection', track);
  proxy.on('upgrade', (_, socket) => socket.destroy());
  proxy.on('connect', async (req, client, head) => {
    try {
      const target = await destination(req.url ?? '', true);
      if (client.destroyed || !proxy.listening) return;
      const upstream = dial(target);
      client.once('close', () => upstream.destroy());
      upstream.once('close', () => client.destroy());
      upstream.once('connect', () => {
        client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
        if (head.length) upstream.write(head);
        client.pipe(upstream).pipe(client);
      });
    } catch {
      client.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n');
    }
  });

  proxy.listen(0, '127.0.0.1');
  await once(proxy, 'listening');
  const { port } = proxy.address() as net.AddressInfo;
  return {
    server: 'http://127.0.0.1:' + port,
    close: () => new Promise<void>((resolve) => {
      proxy.close(() => resolve());
      for (const socket of sockets) socket.destroy();
    }),
  };
}
