import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { SheetComponent } from './sheet.component';

@Component({
  imports: [SheetComponent],
  template: `
    <mc-sheet [open]="true" [keeps]="keeps()" title="A sheet" (closed)="closed.set(closed() + 1)">
      <p>Some words</p>
      <input type="file" />
    </mc-sheet>
  `,
})
class HostComponent {
  readonly closed = signal(0);
  readonly keeps = signal(false);
}

describe('SheetComponent', () => {
  const render = () => {
    const fixture = TestBed.createComponent(HostComponent);
    fixture.detectChanges();
    const dialog = (fixture.nativeElement as HTMLElement).querySelector('dialog')!;
    const words = dialog.querySelector('.body p')!;
    const press = (at: Element) =>
      at.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    const click = (at: Element) => at.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    const host = fixture.componentInstance;
    const keep = () => {
      host.keeps.set(true);
      fixture.detectChanges();
    };
    return { dialog, words, press, click, keep, closed: () => host.closed() };
  };

  it('closes on Escape, not when a file field inside was left without a file', () => {
    const { dialog, closed } = render();
    const field = dialog.querySelector('input')!;
    field.dispatchEvent(new Event('cancel', { bubbles: true }));
    expect(closed()).toBe(0);

    const escape = new Event('cancel', { cancelable: true });
    dialog.dispatchEvent(escape);
    expect(closed()).toBe(1);
    // Its owner closes it, never the browser.
    expect(escape.defaultPrevented).toBe(true);
  });

  it('closes on a click beside it, not on one that began inside', () => {
    const { dialog, words, press, click, closed } = render();
    press(words);
    click(words);
    expect(closed()).toBe(0);

    // A text selected inside and let go outside: the browser says the click
    // was on the dialog.
    press(words);
    click(dialog);
    expect(closed()).toBe(0);

    press(dialog);
    click(dialog);
    expect(closed()).toBe(1);
  });

  it('keeps a form open on a click beside it, and closes it on Escape', () => {
    const { dialog, press, click, keep, closed } = render();
    keep();
    press(dialog);
    click(dialog);
    expect(closed()).toBe(0);
    dialog.dispatchEvent(new Event('cancel', { cancelable: true }));
    expect(closed()).toBe(1);
  });
});
