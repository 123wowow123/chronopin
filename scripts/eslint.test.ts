import { ESLint } from 'eslint';
import { expect, it } from 'vitest';

const eslint = new ESLint();
const filePath = 'src/components/Gallery.tsx';

it('catches broken TSX with the Next, React, Hooks, import, accessibility and TypeScript rules', async () => {
  const [result] = await eslint.lintText(`
    import Image from 'next/image';
    import { useState } from 'react';

    export function Gallery({ urls }: { urls: string[] }) {
      if (urls.length) useState(0);
      const unused = 0;
      if (!urls.length) return <img src="/empty.png" alt="Empty" />;
      return urls.map(url => <Image src={url} />);
    }
    export default [Gallery];
  `, { filePath });

  expect(result.messages.map(message => message.ruleId)).toEqual(expect.arrayContaining([
    '@next/next/no-img-element',
    '@typescript-eslint/no-unused-vars',
    'import/no-anonymous-default-export',
    'jsx-a11y/alt-text',
    'react/jsx-key',
    'react-hooks/rules-of-hooks',
  ]));
});

it('accepts a keyed Next Image with alt text and a JSX-only import', async () => {
  const [result] = await eslint.lintText(`
    import Image from 'next/image';

    export function Gallery({ urls }: { urls: string[] }) {
      return urls.map(url => <Image key={url} src={url} alt="" width={64} height={64} />);
    }
  `, { filePath });

  expect(result.messages).toEqual([]);
});
