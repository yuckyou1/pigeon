import { newTemplate, type TemplateDraft } from './model'

export type StarterMode = 'personal' | 'professional' | 'branded'
type StarterCategory = 'Outreach' | 'Follow-up' | 'Client care' | 'Updates'
export type Starter = {
  id: string
  name: string
  category: StarterCategory
  subject: string
  paragraphs: readonly string[]
}

export const starterModes: readonly { value: StarterMode; label: string }[] = [
  { value: 'personal', label: 'Personal outreach' },
  { value: 'professional', label: 'Professional corporate' },
  { value: 'branded', label: 'Branded announcement' },
]

export const starterTemplates = [
  {
    id: 'business-introduction', name: 'Business introduction', category: 'Outreach',
    subject: 'An introduction for {{organization | default: "your team"}}',
    paragraphs: [
      'I wanted to introduce myself and learn what your team is working on this quarter.',
      'If this is a good time to connect, would you be open to a short introductory conversation?',
    ],
  },
  {
    id: 'service-proposal', name: 'Service proposal', category: 'Outreach',
    subject: 'Service proposal for {{organization | default: "your team"}}',
    paragraphs: [
      'I wanted to share a proposal for your review. It can be adapted to the scope, timeline, and budget that make sense for your team.',
      'Please let me know which points you would like to discuss or revise.',
    ],
  },
  {
    id: 'education-outreach', name: 'Educational institution outreach', category: 'Outreach',
    subject: 'An introduction for {{organization | default: "your institution"}}',
    paragraphs: [
      'I’m reaching out to learn whether this would be relevant to your staff or students.',
      'If someone else handles these inquiries, I would appreciate a referral to the right office.',
    ],
  },
  {
    id: 'partnership-inquiry', name: 'Partnership inquiry', category: 'Outreach',
    subject: 'A potential partnership with {{organization | default: "your team"}}',
    paragraphs: [
      'I’d like to explore whether there is a project we could work on together.',
      'If you’re open to it, I can share an outline and we can decide whether a conversation would be worthwhile.',
    ],
  },
  {
    id: 'appointment-request', name: 'Appointment request', category: 'Outreach',
    subject: 'Would you have time for a short meeting?',
    paragraphs: [
      'I’d like to meet briefly to discuss the topic below and answer any questions.',
      'What time works for you this week or next? Please include your time zone so I can send the correct invitation.',
    ],
  },
  {
    id: 'first-follow-up', name: 'First follow-up', category: 'Follow-up',
    subject: 'Following up on my previous note',
    paragraphs: [
      'I’m following up on my earlier message. I’d be happy to clarify anything or share more detail if useful.',
      'Is this something you’d like to discuss?',
    ],
  },
  {
    id: 'second-follow-up', name: 'Second follow-up', category: 'Follow-up',
    subject: 'Is there a better time to connect?',
    paragraphs: [
      'I wanted to check whether now is the right time to talk. If your priorities have changed, that’s fine.',
      'If someone else is a better contact for this topic, I’d appreciate your guidance.',
    ],
  },
  {
    id: 'final-follow-up', name: 'Final follow-up', category: 'Follow-up',
    subject: 'Closing the loop',
    paragraphs: [
      'I’ll close the loop on my earlier notes. There’s no need to reply if this isn’t relevant.',
      'If the topic becomes useful later, feel free to get in touch.',
    ],
  },
  {
    id: 'thank-you', name: 'Thank-you email', category: 'Client care',
    subject: 'Thank you for your time',
    paragraphs: [
      'Thank you for taking the time to speak with me. I appreciated hearing your perspective.',
      'Please let me know if there are any questions or next steps I should follow up on.',
    ],
  },
  {
    id: 'client-onboarding', name: 'Client onboarding', category: 'Client care',
    subject: 'Getting started with {{organization | default: "your team"}}',
    paragraphs: [
      'I’m looking forward to working together. To get started, let’s confirm the main contact, the first milestone, and the best way to share materials.',
      'Please reply with anything we should prepare before the kickoff.',
    ],
  },
  {
    id: 'general-announcement', name: 'General announcement', category: 'Updates',
    subject: 'An update for {{organization | default: "your team"}}',
    paragraphs: [
      'I’m getting in touch with an update that may be relevant to your team.',
      'If you have questions or would like more detail, please reply to this email.',
    ],
  },
  {
    id: 'product-introduction', name: 'Product or service introduction', category: 'Updates',
    subject: 'A product or service introduction',
    paragraphs: [
      'I’d like to introduce an option your team may want to evaluate.',
      'If it is relevant to your work, I can share more detail or arrange a short demonstration.',
    ],
  },
] as const satisfies readonly Starter[]

export function starterDraft(starter: Starter, mode: StarterMode): TemplateDraft {
  const paragraph = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] })
  const paragraphs = ['Hi {{first_name | default: "there"}},', ...starter.paragraphs, 'Best,', '{{sender_name}}']
  const content = paragraphs.map(paragraph)
  if (mode !== 'personal') {
    const heading = {
      type: 'heading', attrs: { level: 2 }, content: [{
        type: 'text', text: starter.name,
        ...(mode === 'branded' ? { marks: [{ type: 'textStyle', attrs: { color: '#334d9e' } }] } : {}),
      }],
    }
    content.unshift(heading)
  }
  return {
    ...newTemplate(), name: starter.name, category: starter.category,
    source: { subject: starter.subject, fallbacks: {}, body: { rich: { type: 'doc', content }, plain: null } },
  }
}
