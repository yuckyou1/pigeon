import type { JSONContent } from '@tiptap/react'
import type { Asset, Attachment } from './model'

export const emailFonts = ['Arial', 'Georgia', 'Trebuchet MS', 'Courier New', 'Times New Roman', 'Verdana', 'Tahoma', 'Segoe UI', 'Helvetica']
export const imageMediaTypes = ['image/png', 'image/jpeg']
const genericFonts = ['sans-serif', 'serif', 'monospace']
const digestPattern = /^[a-f0-9]{64}$/
const cidPattern = /^cid:pigeon-([a-f0-9]{64})@inline\.pigeon$/

export type InlineImage = { digest: string; alt: string; width: number; height: number }

export function safeLink(value: string) {
  if (!value || value.trim() !== value || /[\\{}\x00-\x20\x7f]/.test(value)) return false
  if (/^tel:\+?[0-9]{3,15}$/.test(value)) return true
  try {
    const url = new URL(value)
    if (url.protocol === 'mailto:') return /^[^?%@]+@[^?%@]+\.[^?%@]+$/.test(url.pathname) && !url.search && !url.hash
    return ['https:', 'http:'].includes(url.protocol) && Boolean(url.hostname) && !url.username && !url.password
  } catch {
    return false
  }
}

export function emailFont(value: string) {
  const first = (value.split(',')[0] ?? '').trim().replace(/^['"]|['"]$/g, '')
  return [...emailFonts, ...genericFonts].find((font) => first.toLowerCase() === font.toLowerCase()) ?? null
}

export function emailFontSize(value: string) {
  const match = /^(\d{1,2})(px|pt)$/.exec(value.trim())
  if (!match) return null
  const pixels = Math.round(Number(match[1]) * (match[2] === 'pt' ? 4 / 3 : 1))
  return pixels >= 8 && pixels <= 48 ? `${pixels}px` : null
}

export function emailColor(value: string) {
  const text = value.trim().toLowerCase()
  if (/^#[a-f0-9]{6}$/.test(text)) return text
  if (/^#[a-f0-9]{3}$/.test(text)) return '#' + [...text.slice(1)].map((part) => part + part).join('')
  const rgb = /^rgb\(\s*(\d{1,3}),\s*(\d{1,3}),\s*(\d{1,3})\s*\)$/.exec(text)
  if (!rgb) return null
  const channels = rgb.slice(1).map(Number)
  return channels.every((channel) => channel <= 255) ? '#' + channels.map((channel) => channel.toString(16).padStart(2, '0')).join('') : null
}

export function inlineImage(value: Record<string, unknown>): InlineImage | null {
  const { digest, alt } = value
  const width = Number(value.width)
  const height = Number(value.height)
  if (typeof digest !== 'string' || !digestPattern.test(digest) || typeof alt !== 'string' || !alt.trim()
    || new TextEncoder().encode(alt).length > 256 || /[\x00-\x1f\x7f]/.test(alt)
    || !Number.isInteger(width) || !Number.isInteger(height) || width < 1 || width > 1200 || height < 1 || height > 1200) return null
  return { digest, alt, width, height }
}

export function inlineDigests(node: JSONContent): string[] {
  if (node.type === 'inlineImage') {
    const image = node.attrs && inlineImage(node.attrs)
    return image ? [image.digest] : []
  }
  return [...new Set(node.content?.flatMap(inlineDigests) ?? [])]
}

export function reconcileInlineImages(previous: JSONContent, next: JSONContent, references: Attachment[], assets: Asset[], added?: Attachment) {
  const old = new Set(inlineDigests(previous))
  const keep = new Set(inlineDigests(next))
  const result = references.filter((reference) => !old.has(reference.digest) || keep.has(reference.digest))
  const present = new Set(result.map((item) => item.digest))
  for (const digest of keep) {
    const asset = assets.find((item) => item.digest === digest)
    const reference = added?.digest === digest ? added : asset && { digest, displayName: asset.originalName }
    if (reference && !present.has(digest)) result.push(reference)
  }
  return result
}

function inertFragment(source: string) {
  const template = document.createElement('template')
  template.innerHTML = source
  return template
}

const allowed = new Set(['a', 'b', 'blockquote', 'br', 'div', 'em', 'font', 'h1', 'h2', 'h3', 'hr', 'i', 'li',
  'mark', 'ol', 'p', 's', 'span', 'strike', 'strong', 'u', 'ul', 'del', 'table', 'thead', 'tbody', 'tfoot', 'tr', 'th', 'td'])
const discarded = new Set(['audio', 'button', 'canvas', 'embed', 'form', 'iframe', 'input', 'link', 'math', 'meta', 'noscript',
  'object', 'script', 'select', 'style', 'svg', 'template', 'textarea', 'video'])

function styleFor(element: HTMLElement) {
  const original = element.style
  const styles: [string, string | null][] = [
    ['font-family', emailFont(original.fontFamily || element.getAttribute('face') || '')],
    ['font-size', emailFontSize(original.fontSize)],
    ['color', emailColor(original.color || element.getAttribute('color') || '')],
    ['background-color', emailColor(original.backgroundColor)],
    ['font-weight', /^(?:bold|[6-9]00)$/.test(original.fontWeight) ? 'bold' : null],
    ['font-style', original.fontStyle === 'italic' ? 'italic' : null],
    ['text-decoration', original.textDecorationLine.split(' ').filter((part) => part === 'line-through' || part === 'underline').join(' ')],
    ['text-align', /^(?:left|center|right)$/.test(original.textAlign) ? original.textAlign : null],
    ['margin-left', /^(?:24|48|72|96)px$/.test(original.marginLeft) ? original.marginLeft : null],
  ]
  return styles.filter(([, value]) => value).map(([key, value]) => `${key}:${value}`).join(';')
}

function copyComposerNode(node: Node, to: ParentNode, document: Document, allowedImages: ReadonlySet<string>, insideTable = false) {
  if (node.nodeType === Node.TEXT_NODE) { to.append(document.createTextNode(node.textContent ?? '')); return }
  if (!(node instanceof HTMLElement) || discarded.has(node.localName)) return
  if (node.localName === 'img') {
    const image = inlineImage({ digest: node.dataset.pigeonAsset ?? inlineCid(node.getAttribute('src') ?? ''),
      alt: node.getAttribute('alt'), width: node.getAttribute('width'), height: node.getAttribute('height') })
    if (image && allowedImages.has(image.digest)) {
      const element = document.createElement('img')
      element.dataset.pigeonAsset = image.digest
      element.setAttribute('alt', image.alt)
      element.setAttribute('width', String(image.width))
      element.setAttribute('height', String(image.height))
      to.append(element)
    }
    return
  }
  const tag = node.localName === 'font' ? 'span' : node.localName === 'th' ? 'td' : node.localName
  if (!allowed.has(node.localName) || (tag === 'a' && !safeLink(node.getAttribute('href') ?? ''))
    || (node.closest('table table') && insideTable && ['table', 'thead', 'tbody', 'tfoot', 'tr', 'td'].includes(tag))) {
    for (const child of node.childNodes) copyComposerNode(child, to, document, allowedImages, insideTable)
    return
  }
  const element = document.createElement(tag)
  const style = styleFor(node)
  if (style) element.setAttribute('style', style)
  if (tag === 'a') element.setAttribute('href', node.getAttribute('href')!)
  if (tag === 'ol' && /^[1-9]\d{0,2}$/.test(node.getAttribute('start') ?? '')) element.setAttribute('start', node.getAttribute('start')!)
  if ((tag === 'p' || /^h[1-3]$/.test(tag)) && /^[1-4]$/.test(node.dataset.indent ?? '')) element.dataset.indent = node.dataset.indent
  if (tag === 'table') {
    const accent = emailColor(node.dataset.pigeonAccent ?? node.style.borderLeftColor)
    if (accent) element.dataset.pigeonAccent = accent
  }
  if (tag === 'td') {
    const width = Number(node.getAttribute('width'))
    const padding = node.dataset.pigeonPadding ?? node.style.padding.replace(/px$/, '')
    if (Number.isInteger(width) && width > 0 && width <= 600) element.setAttribute('width', String(width))
    if (/^(?:[0-9]|1[0-6])$/.test(padding)) element.dataset.pigeonPadding = padding
  }
  for (const child of node.childNodes) copyComposerNode(child, element, document, allowedImages, insideTable || tag === 'table')
  to.append(element)
}

export function sanitizeComposerHtml(source: string, images: ReadonlySet<string> = new Set()) {
  const parsed = inertFragment(source)
  const clean = document.createElement('template')
  for (const node of parsed.content.childNodes) copyComposerNode(node, clean.content, clean.content.ownerDocument, images)
  return clean.innerHTML
}

export function inlineCid(source: string) { return cidPattern.exec(source)?.[1] ?? null }

export function validImageDataUrl(value: string) {
  return value.length <= 1_400_000 && /^data:image\/(?:png|jpeg);base64,[A-Za-z0-9+/]+={0,2}$/.test(value)
}

export async function decodeImageData(value: string) {
  if (!validImageDataUrl(value)) throw new Error('This image cannot be opened.')
  const image = new Image()
  image.src = value
  await image.decode()
  return { width: image.naturalWidth, height: image.naturalHeight }
}

export function previewHtml(html: string, images: Record<string, string> = {}) {
  const template = inertFragment(html)
  const digests = new Set<string>()
  let remote = false
  // The backend owns the emitted HTML. The preview permits inline styling and managed raster images.
  for (const element of template.content.querySelectorAll('script,style,base,meta,link,iframe,frame,object,embed,form,template,svg,math,video,audio,source')) element.remove()
  for (const element of template.content.querySelectorAll('*')) {
    for (const attribute of [...element.attributes]) {
      if (/^on/i.test(attribute.name) || attribute.name === 'href' || attribute.name === 'background') element.removeAttribute(attribute.name)
    }
  }
  for (const image of template.content.querySelectorAll('img')) {
    const source = image.getAttribute('src') ?? ''
    const digest = inlineCid(source)
    image.removeAttribute('srcset')
    image.removeAttribute('src')
    if (digest) {
      if (digests.size < 10) digests.add(digest)
      const data = images[digest]
      if (digests.has(digest) && data && validImageDataUrl(data)) image.setAttribute('src', data)
    } else if (source) remote = true
  }
  return { html: template.innerHTML, digests: [...digests], remote }
}
