import { TestBed } from '@angular/core/testing';

import { LinkedTextComponent, linkedPieces } from './linked-text.component';

describe('a line with addresses', () => {
  const links = (text: string) =>
    linkedPieces(text)
      .filter((p) => p.href)
      .map((p) => p.text);
  const whole = (text: string) =>
    linkedPieces(text)
      .map((p) => p.text)
      .join('');

  it('makes a link of each web address, and of nothing else', () => {
    const line = 'Sign off “A film”: http://pc.local:5720/films/a/pages/brief.';
    expect(linkedPieces(line)).toEqual([
      { text: 'Sign off “A film”: ' },
      {
        text: 'http://pc.local:5720/films/a/pages/brief',
        href: 'http://pc.local:5720/films/a/pages/brief',
      },
      { text: '.' },
    ]);
    expect(links('See (https://keo.example/a) and https://x.example/b_(c)!')).toEqual([
      'https://keo.example/a',
      'https://x.example/b_(c)',
    ]);
    for (const no of [
      'no address',
      'javascript:alert(1)',
      'file:///etc/passwd',
      'https://',
      'http://keo.example@evil.example/',
      'ftp://x.example/a',
    ]) {
      expect(links(no), no).toEqual([]);
    }
  });

  it('writes a host that looks like another as it is asked for', () => {
    // (The first letter is a Cyrillic one.)
    expect(links('Sign in again: https://\u0430nthropic.com/login')).toEqual([
      'https://xn--nthropic-06g.com/login',
    ]);
    expect(links('https://EXAMPLE.com/A')).toEqual(['https://EXAMPLE.com/A']);
    expect(links('https://good.example\\@evil.example/')).toEqual([
      'https://good.example/@evil.example/',
    ]);
  });

  it('is shown as it was written, with nothing between a word and a link', () => {
    const line = 'Sign off «https://a.example/x», then https://b.example.';
    const fixture = TestBed.createComponent(LinkedTextComponent);
    fixture.componentRef.setInput('text', line);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).toBe(line);
    const links = [...el.querySelectorAll('a')];
    expect(links.map((a) => [a.href, a.target, a.rel])).toEqual([
      ['https://a.example/x', '_blank', 'noopener noreferrer'],
      ['https://b.example/', '_blank', 'noopener noreferrer'],
    ]);
  });

  it('keeps every word of the line', () => {
    for (const text of [
      '',
      'a https://x.example b',
      'https://a.example, https://b.example;',
      '(http://a.example)',
    ]) {
      expect(whole(text)).toBe(text);
    }
  });
});
