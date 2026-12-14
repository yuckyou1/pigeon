import { describe, expect, it } from 'vitest'
import { starterDraft, starterModes, starterTemplates } from './starterTemplates'

describe('starter templates', () => {
  it('provides twelve distinct drafts which do not seed addresses or attachments', () => {
    expect(starterTemplates).toHaveLength(12)
    expect(new Set(starterTemplates.map(({ id }) => id)).size).toBe(12)
    for (const starter of starterTemplates) {
      for (const { value } of starterModes) {
        const draft = starterDraft(starter, value)
        expect(draft.name).toBe(starter.name)
        expect(draft.category).toBe(starter.category)
        expect(draft.signatureId).toBeNull()
        expect(draft.attachments).toEqual([])
        expect(draft.source.body.plain).toBeNull()
        expect(JSON.stringify(draft.source)).not.toMatch(/@[a-z0-9]|itlead|https?:\/\//i)
      }
    }
  })

  it('keeps a minimal personal version and uses safe inline styling for the branded starter', () => {
    const starter = starterTemplates[0]
    const personal = starterDraft(starter, 'personal')
    const corporate = starterDraft(starter, 'professional')
    const branded = starterDraft(starter, 'branded')
    expect(personal.source.body.rich.content?.every((node) => node.type === 'paragraph')).toBe(true)
    expect(corporate.source.body.rich.content?.[0]?.type).toBe('heading')
    expect(branded.source.body.rich.content?.[0]?.content?.[0]?.marks).toEqual([
      { type: 'textStyle', attrs: { color: '#334d9e' } },
    ])
  })
})
