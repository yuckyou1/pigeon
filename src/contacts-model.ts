export type ContactRow = {
  id: number; revision: number; email: string; firstName: string; lastName: string; organization: string
  jobTitle: string; phone: string; location: string; createdAtMs: number; updatedAtMs: number; suppressed: boolean
}
export type Contact = ContactRow & {
  website: string; notes: string; listIds: number[]; tagIds: number[]
  values: { fieldId: number; value: string }[]; events: { kind: string; occurredAtMs: number }[]
}
export type ContactPage = { rows: ContactRow[]; total: number }
export type Label = { id: number; label: string; count: number }
export type FieldType = 'text' | 'number' | 'date' | 'boolean' | 'url'
export type FieldDefinition = { id: number; label: string; fieldKey: string; fieldType: FieldType }
export type Catalog = { lists: Label[]; tags: Label[]; fields: FieldDefinition[] }
export type CatalogKind = 'list' | 'tag' | 'field'
export const fieldTypes: FieldType[] = ['text', 'number', 'date', 'boolean', 'url']
export const fields = [
  ['firstName', 'First name'], ['lastName', 'Last name'], ['organization', 'Organization'],
  ['jobTitle', 'Job title'], ['website', 'Website'], ['phone', 'Phone'], ['location', 'Location'],
] as const
export const emptyCatalog: Catalog = { lists: [], tags: [], fields: [] }
export const contactTitle = (contact: ContactRow) => [contact.firstName, contact.lastName].filter(Boolean).join(' ') || contact.email
export const readableDate = (time: number) => new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' }).format(time)
