// `npm run build:single`: the whole web app as ONE html file (scripts, styles, workers, wasm, fonts
// and icons inside it), so it opens from disk or any static host with nothing else to fetch.
// Its Content-Security-Policy is a <meta> tag that allows exactly the two inline scripts by hash.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import type { Plugin } from 'vite';

const WORKER =
  /new Worker\(\s*new URL\('\.\/([\w-]+)\.worker\.ts',\s*import\.meta\.url\),\s*\{\s*type:\s*'module'\s*\},?\s*\)/g;

/** Workers can't be fetched from a `file:` page, so each one is bundled into the code that starts it. */
export function inlineWorkers(): Plugin {
  return {
    name: 'bloop-inline-workers',
    enforce: 'pre',
    transform(code, id) {
      if (!code.includes('.worker.ts')) return;
      const names: string[] = [];
      const out = code.replace(WORKER, (_m, name: string) => {
        names.push(name);
        return `new ${name.replace(/\W/g, '_')}Worker()`;
      });
      if (!names.length) return;
      const imports = names
        .map((n) => `import ${n.replace(/\W/g, '_')}Worker from './${n}.worker.ts?worker&inline';`)
        .join('\n');
      return { code: `${imports}\n${out}`, map: null, id };
    },
  };
}

const sha = (text: string) => `'sha256-${createHash('sha256').update(text).digest('base64')}'`;
const safe = (js: string) => js.replace(/<\/(script)/gi, '<\\/$1');

export function singleFile(publicDir: URL, policy: (scriptHashes: string[]) => string): Plugin {
  const icon = `data:image/svg+xml;base64,${readFileSync(new URL('icon.svg', publicDir)).toString('base64')}`;
  const theme = readFileSync(new URL('theme.js', publicDir), 'utf8');
  return {
    name: 'bloop-single-file',
    enforce: 'post',
    generateBundle(_options, bundle) {
      const html = bundle['index.html'];
      if (html?.type !== 'asset') throw new Error('single file: index.html is missing');
      const scripts: string[] = [];
      const styles: string[] = [];
      for (const [name, file] of Object.entries(bundle)) {
        // One chunk has nothing to preload, but Vite leaves its placeholder for the list behind.
        if (file.type === 'chunk' && file.isEntry)
          scripts.push(file.code.replace(/__VITE_PRELOAD__[0-9a-f]{32}/g, 'void 0'));
        else if (file.type === 'chunk') throw new Error(`single file: ${name} was not inlined`);
        else if (name.endsWith('.css')) styles.push(String(file.source));
        else if (name !== 'index.html') throw new Error(`single file: ${name} was not inlined`);
      }
      const inlineScripts = [theme, ...scripts.map(safe)];
      const head = String(html.source)
        .replace(/<script type="module"[^>]*><\/script>/, '')
        .replace(/<link rel="stylesheet"[^>]*>/g, '')
        .replace(/<link rel="modulepreload"[^>]*>/g, '')
        .replace(/<script[^>]*src="\/theme\.js"[^>]*><\/script>/, '')
        .replace('href="/icon.svg"', () => `href="${icon}"`)
        .replace(/<link rel="apple-touch-icon"[^>]*>/, '');
      const meta = `<meta http-equiv="Content-Security-Policy" content="${policy(inlineScripts.map(sha))}" />`;
      const page = head
        // Function replacers: the code contains `$&` and friends, which a string would expand.
        .replace('<head>', () => `<head>\n    ${meta}\n    <script>${inlineScripts[0]}</script>`)
        .replace('</head>', () => `    <style>${styles.join('\n')}</style>\n  </head>`)
        .replace(
          '</body>',
          () => `    <script type="module">${inlineScripts[1]}</script>\n  </body>`,
        );
      for (const name of Object.keys(bundle)) if (name !== 'index.html') delete bundle[name];
      html.source = page;
    },
  };
}
