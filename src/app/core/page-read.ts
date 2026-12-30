/** Mother Claude's own tool for public web pages (`page_read`,
 * docs/BROWSER.md "Public pages"), as Claude's sessions and ChatGPT's
 * conversations name it. */
const PAGE_READ = /^mcp__(?:plugin_mother-claude_mc|mother_claude)__page_read$/;

/** Whether a tool call reads a public page through Mother Claude. */
export function isPageRead(tool: string | undefined): boolean {
  return tool !== undefined && PAGE_READ.test(tool);
}

/** The tool whose looks and permissions a call has: a web page is one,
 * whichever way it is read. */
export function shownAs(tool: string): string {
  return isPageRead(tool) ? 'WebFetch' : tool;
}
