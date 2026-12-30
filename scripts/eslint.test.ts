import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { ESLint } from 'eslint';
import { expect, it } from 'vitest';

const eslint = new ESLint();

async function lintGallery(source: string) {
  const [result] = await eslint.lintText(source, { filePath: 'src/components/Gallery.tsx' });
  // Oxlint reads files. Keep the fixture away from normal source scans.
  mkdirSync('.scrape', { recursive: true });
  const dir = mkdtempSync('.scrape/lint-');
  try {
    const file = join(dir, 'Gallery.tsx');
    writeFileSync(file, source);
    const run = spawnSync(process.execPath, [
      'node_modules/oxlint/bin/oxlint', '--no-ignore', '--format=json', file,
    ], { encoding: 'utf8' });
    if (run.error) throw run.error;
    const report = JSON.parse(run.stdout) as {
      number_of_files: number;
      diagnostics: { code: string }[];
    };
    expect(report.number_of_files, run.stderr).toBe(1);
    expect(run.status, run.stderr).toBe(report.diagnostics.length ? 1 : 0);
    return {
      eslint: result.messages.map(message => message.ruleId),
      oxlint: report.diagnostics.map(message => message.code),
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

it('reports broken TSX through both lint engines', async () => {
  const result = await lintGallery(`
    import Image from 'next/image';
    import { useState } from 'react';

    export function Gallery({ urls }: { urls: string[] }) {
      if (urls.length) useState(0);
      const unused = 0;
      if (!urls.length) return <img src="/empty.png" alt="Empty" />;
      return urls.map(url => <Image src={url} />);
    }
    export default [Gallery];
  `);

  expect(result.eslint).toEqual(expect.arrayContaining([
    '@next/next/no-img-element',
    '@typescript-eslint/no-unused-vars',
    'react-hooks/rules-of-hooks',
  ]));
  expect(result.oxlint).toEqual(expect.arrayContaining([
    'import(no-anonymous-default-export)',
    'jsx-a11y(alt-text)',
    'react(jsx-key)',
  ]));
});

it('accepts a keyed Next Image with alt text and a JSX-only import', async () => {
  const result = await lintGallery(`
    import Image from 'next/image';

    export function Gallery({ urls }: { urls: string[] }) {
      return urls.map(url => <Image key={url} src={url} alt="" width={64} height={64} />);
    }
  `);

  expect(result).toEqual({ eslint: [], oxlint: [] });
});
