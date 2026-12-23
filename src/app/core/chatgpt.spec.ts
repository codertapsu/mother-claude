import {
  assistantName,
  chatGptEfforts,
  isChatGpt,
  normalizeChatGptConversations,
  normalizeChatGptModels,
} from './chatgpt';

describe('ChatGPT, as the client reads it', () => {
  it('reads the models, whatever a newer server adds or leaves out', () => {
    const models = normalizeChatGptModels({
      models: [
        {
          id: 'a',
          name: 'A',
          isDefault: true,
          efforts: [{ id: 'low', description: 'Fast' }, { id: 'ultra' }, {}],
          new: 1,
        },
        { id: 'b', efforts: [{ id: 'low' }, { id: 'someday' }] },
        { name: 'no id' },
        null,
      ],
    });
    expect(models.map((m) => [m.id, m.name])).toEqual([
      ['a', 'A'],
      ['b', 'b'],
    ]);
    // A model's own; the default's when none is named; else all of them.
    expect(chatGptEfforts(models, 'b')).toEqual(['low', 'someday']);
    expect(chatGptEfforts(models)).toEqual(['low', 'ultra']);
    expect(chatGptEfforts(models, 'gone')).toEqual(['low', 'ultra', 'someday']);
    expect(normalizeChatGptModels('nothing')).toEqual([]);
    expect(chatGptEfforts([])).toEqual([]);
  });

  it("reads the app's conversations", () => {
    const page = normalizeChatGptConversations({
      conversations: [{ id: 'x', name: 'Names', cwd: '/w', updatedAt: 5, here: true }, { id: '' }],
      next: 'c2',
    });
    expect(page).toEqual({
      conversations: [
        { id: 'x', name: 'Names', cwd: '/w', updatedAt: 5, here: true, folderHere: false },
      ],
      next: 'c2',
    });
    expect(normalizeChatGptConversations(null)).toEqual({ conversations: [] });
  });

  it('knows whose session one is', () => {
    expect(isChatGpt({ assistant: 'chatgpt' })).toBe(true);
    expect([
      assistantName({ assistant: 'chatgpt' }),
      assistantName({}),
      assistantName(null),
    ]).toEqual(['ChatGPT', 'Claude', 'Claude']);
  });
});
