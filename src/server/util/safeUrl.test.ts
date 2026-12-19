import { describe, expect, it } from 'vitest';
import {
  isBlockedHostname,
  isPrivateOrReservedIp,
  parseSafePublicUrl,
  readResponseBuffer,
  redactUrlSecrets,
} from './safeUrl';

describe('safeUrl SSRF & scheme guards', () => {
  it('blocks private, loopback, link-local, CGNAT, and IPv4-mapped IPv6 addresses', () => {
    expect(isPrivateOrReservedIp('127.0.0.1')).toBe(true);
    expect(isPrivateOrReservedIp('10.0.0.5')).toBe(true);
    expect(isPrivateOrReservedIp('172.18.0.3')).toBe(true);
    expect(isPrivateOrReservedIp('192.168.1.10')).toBe(true);
    expect(isPrivateOrReservedIp('169.254.169.254')).toBe(true);
    expect(isPrivateOrReservedIp('100.64.0.1')).toBe(true);
    expect(isPrivateOrReservedIp('0.0.0.0')).toBe(true);
    expect(isPrivateOrReservedIp('::1')).toBe(true);
    expect(isPrivateOrReservedIp('::ffff:127.0.0.1')).toBe(true);
    expect(isPrivateOrReservedIp('::ffff:7f00:1')).toBe(true);
    expect(isPrivateOrReservedIp('::ffff:a9fe:a9fe')).toBe(true);
    expect(isPrivateOrReservedIp('fe80::1')).toBe(true);
    expect(isPrivateOrReservedIp('fd00::1')).toBe(true);

    expect(isPrivateOrReservedIp('8.8.8.8')).toBe(false);
    expect(isPrivateOrReservedIp('172.32.0.1')).toBe(false);
    expect(isPrivateOrReservedIp('100.128.0.1')).toBe(false);
    expect(isPrivateOrReservedIp('2606:4700:4700::1111')).toBe(false);
  });

  it('blocks non-http schemes, dotless Docker service names, and octal/integer loopback URLs', () => {
    expect(() => parseSafePublicUrl('file:///proc/self/environ')).toThrow(/http\(s\)/i);
    expect(() => parseSafePublicUrl('javascript:alert(1)')).toThrow(/http\(s\)/i);
    expect(() => parseSafePublicUrl('http://faiss:5050/faiss/reset')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('http://postgres:5432/')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('http://localhost:9000/')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('http://169.254.169.254/metadata/instance')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('http://2130706433/')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('http://0x7f000001/')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('http://[::ffff:127.0.0.1]/')).toThrow(/private or disallowed/i);
    expect(() => parseSafePublicUrl('https://user:pass@example.com/')).toThrow(/credentials/i);

    expect(parseSafePublicUrl('https://www.chronopin.com/pin/1').hostname).toBe('www.chronopin.com');
  });

  it(' detects internal hostnames', () => {
    expect(isBlockedHostname('faiss')).toBe(true);
    expect(isBlockedHostname('app.localhost')).toBe(true);
    expect(isBlockedHostname('metadata.google.internal')).toBe(true);
    expect(isBlockedHostname('example.com')).toBe(false);
  });

  it('caps streamed response buffers', async () => {
    const res = new Response(new Uint8Array(1024));
    await expect(readResponseBuffer(res, 512)).rejects.toThrow(/exceeded limit/);
    const ok = new Response(new Uint8Array([10, 20, 30]));
    expect(await readResponseBuffer(ok, 512)).toEqual(Buffer.from([10, 20, 30]));
  });

  it('redacts query-string API keys in error messages', () => {
    const msg = 'GET https://www.googleapis.com/youtube/v3/videos?id=abc&key=AIzaSySecret123&part=snippet failed with 403';
    expect(redactUrlSecrets(msg)).toBe(
      'GET https://www.googleapis.com/youtube/v3/videos?id=abc&key=[REDACTED]&part=snippet failed with 403',
    );
  });
});
