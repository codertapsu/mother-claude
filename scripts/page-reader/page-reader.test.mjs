// The page reader the app has inside is the one its source makes.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { it } from 'node:test';

import { ASSET, bundle } from './build.mjs';
import { withoutPictureAddresses } from './reader.ts';

it('names a picture by what it shows, not by its address', () => {
  const of = withoutPictureAddresses;
  assert.equal(of('![Hà Nội](https://a.test/x.jpg?w=1&s=2) là thủ đô'), '![Hà Nội] là thủ đô');
  const link = '[![A cat](https://a.test/cat_(1).png)](https://a.test/cats)';
  assert.equal(of(link), '[![A cat]](https://a.test/cats)');
  const two = '![a](data:x) and ![b [c]](https://b.test/) [d](https://d.test/)';
  assert.equal(of(two), '![a] and ![b [c]] [d](https://d.test/)');
  assert.equal(of('No picture! [a](https://a.test/)'), 'No picture! [a](https://a.test/)');
  // Code stays as it is, and a backtick alone is none.
  const code = '`![Alt](https://a.test/)` and ``a ` ![b](c)``\n\n```md\n![x](y) `z`\n```\n';
  assert.equal(of(`${code}![d](e)`), `${code}![d]`);
  assert.equal(of('It`s ![a](b)'), 'It`s ![a]');
});

it('the bundled page reader is up to date (npm run page-reader:build)', async () => {
  assert.equal(readFileSync(ASSET, 'utf8'), await bundle());
});
