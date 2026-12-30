import { buildPreview } from '../shared/tool-preview.component';
import { toolSummary } from '../shared/util';
import { toolIcon, toolLabel } from '../pages/session-detail/tool-icons';
import { activityText } from './browser';
import { isPageRead, shownAs } from './page-read';
import { familyOf } from './permission-rules';

/** Mother Claude's page reader is shown, and allowed, as reading a web page. */
describe('page_read', () => {
  const claudes = 'mcp__plugin_mother-claude_mc__page_read';
  const chatGpts = 'mcp__mother_claude__page_read';
  const input = { url: 'https://docs.rs/tokio?q=1', picture: true };

  it('is known as Claude and as ChatGPT name it, and no other tool is', () => {
    for (const tool of [claudes, chatGpts]) {
      expect(isPageRead(tool)).toBe(true);
      expect(shownAs(tool)).toBe('WebFetch');
      expect(familyOf(tool)).toBe('fetch');
      expect([toolIcon(tool), toolLabel(tool)]).toEqual(['globe', 'Web page']);
    }
    for (const tool of ['mcp__other__page_read', 'page_read_all', undefined]) {
      expect(isPageRead(tool)).toBe(false);
    }
    expect(familyOf('mcp__other__page_read')).toBe('other');
    expect(toolIcon('mcp__other__page_read')).toBe('plug');
  });

  it('says which page on its card and its steps', () => {
    expect(buildPreview(claudes, input)).toMatchObject({
      kind: 'fetch',
      url: input.url,
      host: 'docs.rs',
    });
    expect(toolSummary(claudes, input)).toBe(input.url);
    const at = { at: 1, session: 's', outcome: 'ok', page: 'https://docs.rs/tokio' };
    expect(activityText({ ...at, tool: 'page_read' })).toBe(
      'Read a public page, without your browser · docs.rs/tokio',
    );
  });
});
