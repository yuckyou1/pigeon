import { useEffect, useRef, useState, type ChangeEvent, type RefObject } from 'react'
import { EditorContent, Extension, Mark, Node, NodeViewWrapper, ReactNodeViewRenderer, useEditor, type Editor, type NodeViewProps, type JSONContent } from '@tiptap/react'
import StarterKit from '@tiptap/starter-kit'
import TextAlign from '@tiptap/extension-text-align'
import { Plugin } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { AlignCenter, AlignLeft, AlignRight, Bold, Eraser, ImagePlus, IndentDecrease, IndentIncrease, Italic, Link2, List, ListOrdered, Minus, Quote, Redo2, Strikethrough, Underline, Undo2 } from 'lucide-react'
import { call, message } from '../data'
import { decodeImageData, emailColor, emailFont, emailFonts, emailFontSize, imageMediaTypes, inlineDigests, inlineImage, safeLink, sanitizeComposerHtml } from './emailContent'
import { useQuery } from './hooks'
import { type Asset, type Attachment, type Body, type SelectedAsset } from './model'

const variableHighlights = Extension.create({
  name: 'pigeonVariableHighlights',
  addProseMirrorPlugins() {
    return [new Plugin({ props: { decorations(state) {
      const decorations: Decoration[] = []
      state.doc.descendants((node, position) => {
        if (!node.isText) return
        for (const match of (node.text ?? '').matchAll(/\{\{[^{}\n]{1,1060}\}\}/g)) {
          const start = position + match.index
          decorations.push(Decoration.inline(start, start + match[0].length, { class: 'studio-variable' }))
        }
      })
      return DecorationSet.create(state.doc, decorations)
    } } })]
  },
})

const textStyle = Mark.create({
  name: 'textStyle',
  addAttributes() {
    return {
      fontFamily: { default: null, rendered: false, parseHTML: (element) => emailFont(element.style.fontFamily) },
      fontSize: { default: null, rendered: false, parseHTML: (element) => emailFontSize(element.style.fontSize) },
      color: { default: null, rendered: false, parseHTML: (element) => emailColor(element.style.color) },
    }
  },
  parseHTML() {
    return [{ tag: 'span[style]', getAttrs: (element: HTMLElement) =>
      emailFont(element.style.fontFamily) || emailFontSize(element.style.fontSize) || emailColor(element.style.color) ? {} : false }]
  },
  renderHTML({ mark }) {
    const styles = [
      ['font-family', emailFont(String(mark.attrs.fontFamily ?? ''))],
      ['font-size', emailFontSize(String(mark.attrs.fontSize ?? ''))],
      ['color', emailColor(String(mark.attrs.color ?? ''))],
    ].filter(([, value]) => value).map(([key, value]) => `${key}:${value}`).join(';')
    return ['span', styles ? { style: styles } : {}, 0]
  },
})

const highlight = Mark.create({
  name: 'highlight',
  addAttributes() {
    return { color: { default: '#fff4b3', rendered: false,
      parseHTML: (element) => emailColor(element.style.backgroundColor) ?? '#fff4b3' } }
  },
  parseHTML() {
    return [{ tag: 'mark' }, { tag: 'span[style]', getAttrs: (element: HTMLElement) => emailColor(element.style.backgroundColor) ? {} : false }]
  },
  renderHTML({ mark }) { return ['mark', { style: `background-color:${emailColor(String(mark.attrs.color)) ?? '#fff4b3'}` }, 0] },
})

const indentation = Extension.create({
  name: 'pigeonIndentation',
  addGlobalAttributes() {
    return [{ types: ['paragraph', 'heading'], attributes: { indent: {
      default: null,
      parseHTML: (element) => {
        const fromMargin = /^(24|48|72|96)px$/.exec(element.style.marginLeft)
        const indent = Number(element.dataset.indent ?? (fromMargin ? Number(fromMargin[1]) / 24 : 0))
        return Number.isInteger(indent) && indent > 0 && indent <= 4 ? indent : null
      },
      renderHTML: ({ indent }) => Number.isInteger(indent) && indent > 0 && indent <= 4
        ? { 'data-indent': indent, style: `margin-left:${indent * 24}px` } : {},
    } } }]
  },
})

function InlineImageView({ node, selected, editor, deleteNode }: NodeViewProps) {
  const image = inlineImage(node.attrs)
  const digest = image?.digest
  const preview = useQuery(async () => {
    if (!digest) return ''
    const data = await call<string>('attachment_inline_preview', { digest })
    await decodeImageData(data)
    return data
  }, [digest])
  const url = preview.value ?? ''
  return <NodeViewWrapper as="span" className="studio-inline-image" data-selected={selected} contentEditable={false}>
    {image && url ? <img src={url} alt={image.alt} width={image.width} height={image.height} />
      : <span className="data-muted">{preview.error || !image ? 'Image unavailable' : 'Loading image…'}</span>}
    {selected && editor.isEditable && <button className="data-button" type="button" onClick={() => deleteNode()}>Remove image</button>}
  </NodeViewWrapper>
}

const managedImage = Node.create({
  name: 'inlineImage', inline: true, group: 'inline', atom: true,
  addAttributes() {
    return {
      digest: { default: null, parseHTML: (element) => element.getAttribute('data-pigeon-asset') },
      alt: { default: '' },
      width: { default: null, parseHTML: (element) => Number(element.getAttribute('width')) },
      height: { default: null, parseHTML: (element) => Number(element.getAttribute('height')) },
    }
  },
  parseHTML() {
    return [{ tag: 'img[data-pigeon-asset]', getAttrs: (element: HTMLElement) => inlineImage({
      digest: element.dataset.pigeonAsset, alt: element.getAttribute('alt'),
      width: element.getAttribute('width'), height: element.getAttribute('height'),
    }) ?? false }]
  },
  renderHTML({ node }) {
    const image = inlineImage(node.attrs)
    return image ? ['img', { 'data-pigeon-asset': image.digest, alt: image.alt, width: image.width, height: image.height }]
      : ['span', { 'data-unavailable-image': '' }]
  },
  addNodeView() { return ReactNodeViewRenderer(InlineImageView, { as: 'span' }) },
})

const emailTable = Node.create({
  name: 'emailTable', group: 'block', content: 'tableRow+',
  addAttributes() {
    return { accent: { default: null, rendered: false, parseHTML: (element) => emailColor(element.dataset.pigeonAccent ?? '') } }
  },
  parseHTML() { return [{ tag: 'table' }] },
  renderHTML({ node }) {
    const accent = emailColor(String(node.attrs.accent ?? ''))
    return ['table', accent ? { role: 'presentation', 'data-pigeon-accent': accent, style: `border-left:3px solid ${accent}` } : { role: 'presentation' }, ['tbody', 0]]
  },
})

const tableRow = Node.create({
  name: 'tableRow', content: 'tableCell+',
  parseHTML() { return [{ tag: 'tr' }] },
  renderHTML() { return ['tr', 0] },
})

function boundedAttribute(value: string, minimum: number, maximum: number) {
  if (!/^\d{1,3}$/.test(value)) return null
  const number = Number(value)
  return number >= minimum && number <= maximum ? number : null
}

const tableCell = Node.create({
  name: 'tableCell', content: '(paragraph|heading|bulletList|orderedList|blockquote|horizontalRule)+',
  addAttributes() {
    return {
      width: { default: null, rendered: false, parseHTML: (element) => boundedAttribute(element.getAttribute('width') ?? '', 1, 600) },
      padding: { default: null, rendered: false, parseHTML: (element) => boundedAttribute(element.dataset.pigeonPadding ?? '', 0, 16) },
    }
  },
  parseHTML() { return [{ tag: 'td' }, { tag: 'th' }] },
  renderHTML({ node }) {
    const width = boundedAttribute(String(node.attrs.width), 1, 600)
    const padding = boundedAttribute(String(node.attrs.padding), 0, 16)
    return ['td', { ...(width ? { width } : {}), ...(padding === null ? {} : { 'data-pigeon-padding': padding, style: `padding:${padding}px` }) }, 0]
  },
})

const extensions = [
  StarterKit.configure({ code: false, codeBlock: false, heading: { levels: [1, 2, 3] },
    link: { openOnClick: false, autolink: false, linkOnPaste: false, isAllowedUri: safeLink, HTMLAttributes: { target: null } } }),
  TextAlign.configure({ types: ['heading', 'paragraph'], alignments: ['left', 'center', 'right'] }),
  indentation, textStyle, highlight, managedImage, emailTable, tableRow, tableCell, variableHighlights,
]

type InlineChange = (rich: JSONContent, reference: Attachment, asset?: Asset) => void
type RichFieldProps = {
  body: Body; onChange: (value: Body['rich']) => void; label: string; readOnly?: boolean
  editorRef?: RefObject<Editor | null>; onInlineImage?: InlineChange; formatting?: 'compact' | 'full'; imageLimitReached?: boolean
  onSourceOpen?: (open: boolean) => void
}

export function RichField({ body, onChange, label, readOnly = false, editorRef, onInlineImage, formatting = 'full', imageLimitReached = false, onSourceOpen }: RichFieldProps) {
  const [pane, setPane] = useState<'rich' | 'source'>('rich')
  const [source, setSource] = useState('')
  const [error, setError] = useState('')
  const selection = useRef(new Set(inlineDigests(body.rich)))
  const editor = useEditor({
    extensions, content: body.rich, editable: !readOnly, shouldRerenderOnTransaction: true,
    editorProps: { attributes: { 'aria-label': label, role: 'textbox', 'aria-multiline': 'true', class: 'studio-document' },
      transformPastedHTML: (html) => sanitizeComposerHtml(html, selection.current) },
    onUpdate: ({ editor: current }) => onChange(current.getJSON()),
  })
  useEffect(() => {
    if (editorRef) editorRef.current = editor
    return () => { if (editorRef) editorRef.current = null }
  }, [editor, editorRef])
  useEffect(() => {
    selection.current = new Set(inlineDigests(body.rich))
    if (editor && JSON.stringify(editor.getJSON()) !== JSON.stringify(body.rich)) editor.commands.setContent(body.rich, { emitUpdate: false })
  }, [editor, body.rich])
  useEffect(() => { editor?.setEditable(!readOnly) }, [editor, readOnly])

  if (!editor) return <p role="status">Opening editor…</p>
  function switchToRich() {
    setPane('rich'); setError(''); onSourceOpen?.(false)
  }
  function applySource() {
    if (!editor) return
    if (new TextEncoder().encode(source).length > 192_000) { setError('HTML source exceeds the editor limit.'); return }
    editor.commands.setContent(sanitizeComposerHtml(source, selection.current), { emitUpdate: true })
    switchToRich()
  }

  return <div className="studio-editor">
    <div className="studio-editor-views studio-segmented" role="group" aria-label={label + ' editing view'}>
      <button type="button" aria-pressed={pane === 'rich'} disabled={!readOnly && pane === 'source' && source !== editor.getHTML()} onClick={switchToRich}>Rich text</button>
      <button type="button" aria-pressed={pane === 'source'} onClick={() => {
        if (pane === 'rich') { setSource(editor.getHTML()); setPane('source'); onSourceOpen?.(true) }
      }}>HTML source</button>
    </div>
    {pane === 'rich' && !readOnly && <Formatting editor={editor} compact={formatting === 'compact'}
      onInlineImage={onInlineImage} imageLimitReached={imageLimitReached} />}
    <div hidden={pane !== 'rich'}><EditorContent editor={editor} /></div>
    {pane === 'source' && <div className="studio-fields studio-source-editor">
      <label>HTML source<textarea value={readOnly ? editor.getHTML() : source} spellCheck={false} rows={10} readOnly={readOnly}
        onChange={(event) => setSource(event.target.value)} /></label>
      {!readOnly && <><p className="data-muted">Apply HTML to save supported formatting and links to your draft. Use the image picker for images.</p>
        <div className="studio-inline"><button className="data-button data-primary" type="button" onClick={applySource}>Apply HTML</button>
          <button className="data-button" type="button" onClick={switchToRich}>Discard HTML changes</button></div></>}
      {error && <p className="studio-error" role="alert">{error}</p>}
    </div>}
  </div>
}

function Formatting({ editor, compact, onInlineImage, imageLimitReached }: {
  editor: Editor; compact: boolean; onInlineImage?: InlineChange; imageLimitReached: boolean
}) {
  const [expanded, setExpanded] = useState(false)
  const [panel, setPanel] = useState<'link' | 'image' | null>(null)
  const [url, setUrl] = useState('')
  const [linkError, setLinkError] = useState('')
  const controls = [
    { name: 'Bold', shortcut: 'Ctrl+B', icon: Bold, active: editor.isActive('bold'), run: () => editor.chain().focus().toggleBold().run() },
    { name: 'Italic', shortcut: 'Ctrl+I', icon: Italic, active: editor.isActive('italic'), run: () => editor.chain().focus().toggleItalic().run() },
    { name: 'Underline', shortcut: 'Ctrl+U', icon: Underline, active: editor.isActive('underline'), run: () => editor.chain().focus().toggleUnderline().run() },
    { name: 'Strikethrough', icon: Strikethrough, active: editor.isActive('strike'), run: () => editor.chain().focus().toggleStrike().run() },
    { name: 'Bulleted list', icon: List, active: editor.isActive('bulletList'), run: () => editor.chain().focus().toggleBulletList().run() },
    { name: 'Numbered list', icon: ListOrdered, active: editor.isActive('orderedList'), run: () => editor.chain().focus().toggleOrderedList().run() },
    { name: 'Blockquote', icon: Quote, active: editor.isActive('blockquote'), run: () => editor.chain().focus().toggleBlockquote().run() },
    { name: 'Horizontal divider', icon: Minus, run: () => editor.chain().focus().setHorizontalRule().run() },
    { name: 'Clear formatting', icon: Eraser, run: () => editor.chain().focus().unsetAllMarks().clearNodes()
      .resetAttributes('paragraph', ['indent', 'textAlign']).run() },
  ]
  function submitLink() {
    if (!safeLink(url)) { setLinkError('Use a complete web address, mailto address, or tel number.'); return }
    const chain = editor.chain().focus().extendMarkRange('link')
    if (editor.state.selection.empty && !editor.isActive('link')) {
      const start = editor.state.selection.from
      chain.insertContent({ type: 'text', text: url }).setTextSelection({ from: start, to: start + url.length }).setLink({ href: url })
    } else chain.setLink({ href: url })
    chain.run(); setPanel(null)
  }
  function changeIndent(delta: number) {
    if (editor.isActive('listItem')) {
      if (delta > 0) editor.chain().focus().sinkListItem('listItem').run()
      else editor.chain().focus().liftListItem('listItem').run()
      return
    }
    const kind = editor.isActive('heading') ? 'heading' : 'paragraph'
    const indent = Math.max(0, Math.min(4, Number(editor.getAttributes(kind).indent ?? 0) + delta))
    editor.chain().focus().updateAttributes(kind, { indent: indent || null }).run()
  }
  function heading(event: ChangeEvent<HTMLSelectElement>) {
    const level = Number(event.target.value)
    const chain = editor.chain().focus()
    if (level === 1 || level === 2 || level === 3) chain.setHeading({ level }).run()
    else chain.setParagraph().run()
  }
  function insertImage(image: NonNullable<ReturnType<typeof inlineImage>>, selected: SelectedAsset) {
    if (!onInlineImage) return
    if (editor.chain().focus().insertContent({ type: 'inlineImage', attrs: image }).setMeta('preventUpdate', true).run()) {
      onInlineImage(editor.getJSON(), selected.reference, selected.asset)
      setPanel(null)
    }
  }
  const advanced = !compact || expanded
  return <>
    <div className="studio-format" role="group" aria-label="Rich-text formatting">
      {controls.slice(0, advanced ? controls.length : 3).map(({ name, shortcut, icon: Icon, active, run }) =>
        <button type="button" key={name} title={name + (shortcut ? ` (${shortcut})` : '')} aria-label={name}
          aria-pressed={active} onClick={run}><Icon size={15} aria-hidden="true" /></button>)}
      <button type="button" title="Edit link" aria-label="Edit link" aria-expanded={panel === 'link'} onClick={() => {
        setUrl(String(editor.getAttributes('link').href ?? '')); setLinkError(''); setPanel(panel === 'link' ? null : 'link')
      }}><Link2 size={15} aria-hidden="true" /></button>
      {onInlineImage && <button type="button" title="Insert inline image" aria-label="Insert inline image" aria-expanded={panel === 'image'}
        disabled={imageLimitReached} onClick={() => setPanel(panel === 'image' ? null : 'image')}><ImagePlus size={15} aria-hidden="true" /></button>}
      <div className="studio-format-history">
        <button type="button" title="Undo (Ctrl+Z)" aria-label="Undo" disabled={!editor.can().undo()}
          onClick={() => editor.chain().focus().undo().run()}><Undo2 size={15} aria-hidden="true" /></button>
        <button type="button" title="Redo (Ctrl+Shift+Z)" aria-label="Redo" disabled={!editor.can().redo()}
          onClick={() => editor.chain().focus().redo().run()}><Redo2 size={15} aria-hidden="true" /></button>
      </div>
      {compact && <button className="studio-format-more" type="button" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
        {expanded ? 'Less formatting' : 'More formatting'}</button>}
    </div>
    {advanced && <div className="studio-format studio-format-type" role="group" aria-label="Typography and alignment">
      <select aria-label="Paragraph style" value={editor.getAttributes('heading').level ?? '0'} onChange={heading}>
        <option value="0">Paragraph</option><option value="1">Heading 1</option><option value="2">Heading 2</option><option value="3">Heading 3</option>
      </select>
      <select aria-label="Font family" value={editor.getAttributes('textStyle').fontFamily ?? ''} onChange={(event) =>
        editor.chain().focus().setMark('textStyle', { ...editor.getAttributes('textStyle'), fontFamily: event.target.value || null }).run()}>
        <option value="">Default font</option>{emailFonts.map((font) => <option key={font}>{font}</option>)}
      </select>
      <select aria-label="Font size" value={editor.getAttributes('textStyle').fontSize ?? ''} onChange={(event) =>
        editor.chain().focus().setMark('textStyle', { ...editor.getAttributes('textStyle'), fontSize: event.target.value || null }).run()}>
        <option value="">Default size</option>{[10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48].map((size) =>
          <option key={size} value={`${size}px`}>{size} px</option>)}
      </select>
      <label className="studio-color-control" title="Text color">Text color <input type="color" aria-label="Text color"
        value={emailColor(String(editor.getAttributes('textStyle').color ?? '')) ?? '#232833'} onChange={(event) =>
          editor.chain().focus().setMark('textStyle', { ...editor.getAttributes('textStyle'), color: event.target.value }).run()} /></label>
      <label className="studio-color-control" title="Highlight color">Highlight <input type="color" aria-label="Highlight color"
        value={emailColor(String(editor.getAttributes('highlight').color ?? '')) ?? '#fff4b3'} onChange={(event) =>
          editor.chain().focus().setMark('highlight', { color: event.target.value }).run()} /></label>
      {editor.isActive('highlight') && <button className="studio-format-more" type="button"
        onClick={() => editor.chain().focus().unsetMark('highlight').run()}>Clear highlight</button>}
      {([['left', AlignLeft], ['center', AlignCenter], ['right', AlignRight]] as const).map(([align, Icon]) =>
        <button type="button" key={align} aria-label={`Align ${align}`} title={`Align ${align}`} aria-pressed={editor.isActive({ textAlign: align })}
          onClick={() => editor.chain().focus().setTextAlign(align).run()}><Icon size={15} aria-hidden="true" /></button>)}
      <button type="button" aria-label="Decrease indentation" title="Decrease indentation" onClick={() => changeIndent(-1)}><IndentDecrease size={15} aria-hidden="true" /></button>
      <button type="button" aria-label="Increase indentation" title="Increase indentation" onClick={() => changeIndent(1)}><IndentIncrease size={15} aria-hidden="true" /></button>
    </div>}
    {panel === 'link' && <div className="studio-link-editor" role="group" aria-label="Edit hyperlink">
      <label>Link address <input value={url} onChange={(event) => setUrl(event.target.value)} onKeyDown={(event) => {
        if (event.key === 'Enter') { event.preventDefault(); submitLink() }
        if (event.key === 'Escape') { setPanel(null); editor.commands.focus() }
      }} /></label>
      <button className="data-button" type="button" onClick={submitLink}>Apply link</button>
      {editor.isActive('link') && <button className="data-button" type="button" onClick={() => {
        editor.chain().focus().extendMarkRange('link').unsetLink().run(); setPanel(null)
      }}>Remove link</button>}
      {linkError && <span className="studio-error" role="alert">{linkError}</span>}
    </div>}
    {panel === 'image' && <ImagePicker onInsert={insertImage} onClose={() => { setPanel(null); editor.commands.focus() }} />}
  </>
}

function ImagePicker({ onInsert, onClose }: {
  onInsert: (image: NonNullable<ReturnType<typeof inlineImage>>, asset: SelectedAsset) => void; onClose: () => void
}) {
  const [chosen, setChosen] = useState<SelectedAsset>()
  const [url, setUrl] = useState('')
  const [alt, setAlt] = useState('')
  const [width, setWidth] = useState(0)
  const [height, setHeight] = useState(0)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function choose() {
    setBusy(true); setError('')
    try {
      const files = await call<SelectedAsset[]>('attachments_pick', { inline: true })
      if (!files.length) return
      const [file] = files
      if (!file || files.length !== 1 || !imageMediaTypes.includes(file.asset.mediaType) || file.asset.bytes > 1_048_576) {
        setError('Choose one PNG or JPEG image up to 1 MiB.'); return
      }
      const data = await call<string>('attachment_inline_preview', { digest: file.asset.digest })
      const decoded = await decodeImageData(data)
      const scale = Math.min(1, 600 / decoded.width, 1200 / decoded.height)
      setWidth(Math.max(1, Math.round(decoded.width * scale)))
      setHeight(Math.max(1, Math.round(decoded.height * scale)))
      setChosen(file); setUrl(data)
    } catch (failure) { if (failure !== 'cancelled') setError(message(failure)) }
    finally { setBusy(false) }
  }
  const image = chosen && inlineImage({ digest: chosen.asset.digest, alt: alt.trim(), width, height })
  return <section className="studio-fields studio-source-editor" aria-label="Insert inline image">
    <div className="studio-inline"><button className="data-button" type="button" onClick={() => void choose()} disabled={busy}>
      {busy ? 'Opening image…' : 'Choose image'}</button>
      <button className="data-button" type="button" onClick={onClose}>Close image picker</button></div>
    {url && <div className="studio-image-picker-preview"><img src={url} alt="Selected image preview" /></div>}
    {chosen && <><label>Alternative text<input value={alt} maxLength={256} onChange={(event) => setAlt(event.target.value)} /></label>
      <div className="studio-inline"><label>Image width<input type="number" min={1} max={1200} value={width} onChange={(event) => setWidth(event.target.valueAsNumber)} /></label>
        <label>Image height<input type="number" min={1} max={1200} value={height} onChange={(event) => setHeight(event.target.valueAsNumber)} /></label></div>
      <button className="data-button data-primary" type="button" disabled={!image} onClick={() => { if (image) onInsert(image, chosen) }}>Insert image</button></>}
    {error && <p className="studio-error" role="alert">{error}</p>}
  </section>
}
