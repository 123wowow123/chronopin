import { ESLint } from 'eslint';
import { expect, it } from 'vitest';

it('runs the import, React and accessibility rules bundled with Next on TSX', async () => {
  // Exercise the three plugins with version-specific peer overrides in package.json.
  const [result] = await new ESLint().lintText(`
    import Image from 'next/image';
    export function Gallery({ urls }: { urls: string[] }) {
      return urls.map(url => <Image src={url} />);
    }
    export default [Gallery];
  `, { filePath: 'src/components/Gallery.tsx' });

  expect(result.messages.map(message => message.ruleId)).toEqual(expect.arrayContaining([
    'import/no-anonymous-default-export',
    'react/jsx-key',
    'jsx-a11y/alt-text',
  ]));
});
