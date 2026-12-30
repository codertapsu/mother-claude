#!/usr/bin/env node
// Bundles the page reader (reader.ts) into src-tauri/assets/page-reader.js,
// which the app has inside. `--check`: only say whether that is up to date.

import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as esbuild from 'esbuild';

const here = dirname(fileURLToPath(import.meta.url));
export const ASSET = join(here, '..', '..', 'src-tauri', 'assets', 'page-reader.js');

/** The bundle: `mcPage.page(selector)` and `mcPage.wake()`. */
export async function bundle() {
  const built = await esbuild.build({
    entryPoints: [join(here, 'reader.ts')],
    bundle: true,
    write: false,
    format: 'iife',
    globalName: 'mcPage',
    platform: 'browser',
    target: 'chrome116',
    minify: true,
    charset: 'ascii',
    legalComments: 'none',
  });
  const by = '// Made by scripts/page-reader/build.mjs from the extension’s reader: do not edit.\n';
  return by.replace('’', "'") + built.outputFiles[0].text;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const text = await bundle();
  if (process.argv.includes('--check')) {
    const same = readFileSync(ASSET, 'utf8') === text;
    console.log(same ? 'page-reader.js is up to date' : 'page-reader.js is out of date');
    process.exit(same ? 0 : 1);
  }
  writeFileSync(ASSET, text);
  console.log(`${ASSET}: ${text.length} bytes`);
}
