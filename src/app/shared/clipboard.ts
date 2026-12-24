/**
 * Puts `text` on the clipboard: the async Clipboard API, else (a non-secure
 * context, a webview without it) a hidden textarea and `execCommand('copy')`.
 * Whether it worked.
 */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return legacyCopy(text);
  }
}

/** Whether this browser puts a picture on the clipboard (one served
 * without TLS does not). */
export function copiesPictures(): boolean {
  return typeof ClipboardItem !== 'undefined' && !!navigator.clipboard?.write;
}

/**
 * Puts a picture on the clipboard, to paste into another app or a page. A
 * clipboard takes PNG alone, so any other kind is drawn again as one; it is
 * handed over as a promise, since Safari and the desktop app's window only
 * take what is given while the press is still being answered. Whether it
 * worked.
 */
export async function copyPicture(picture: Blob): Promise<boolean> {
  if (!copiesPictures()) return false;
  try {
    const png = picture.type === 'image/png' ? Promise.resolve(picture) : asPng(picture);
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': png })]);
    return true;
  } catch {
    return false;
  }
}

async function asPng(picture: Blob): Promise<Blob> {
  const image = await createImageBitmap(picture);
  try {
    const canvas = document.createElement('canvas');
    canvas.width = image.width;
    canvas.height = image.height;
    canvas.getContext('2d')?.drawImage(image, 0, 0);
    return await new Promise<Blob>((done, fail) =>
      canvas.toBlob((b) => (b ? done(b) : fail(new Error('not drawn'))), 'image/png'),
    );
  } finally {
    image.close();
  }
}

function legacyCopy(text: string): boolean {
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}
