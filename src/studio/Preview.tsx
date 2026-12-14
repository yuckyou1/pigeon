import { useMemo, useState } from 'react'
import { call } from '../data'
import { decodeImageData, previewHtml } from './emailContent'
import { useQuery } from './hooks'
import { describeIssue, displayBytes, type Asset, type Attachment, type Rendered, type Variable } from './model'

type Envelope = { from?: string; to?: string; replyTo?: string; signature?: string | null; estimatedBytes?: number | null }
type PreviewProps = {
  rendered?: Rendered; variables?: Variable[]; error?: string; label?: string
  envelope?: Envelope; attachments?: Attachment[]; assets?: Asset[]
}
const previewPolicy = "default-src 'none'; style-src-attr 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'"

export function Preview({ rendered, variables, error, label = 'Message preview', envelope, attachments, assets }: PreviewProps) {
  const [format, setFormat] = useState<'desktop' | 'mobile' | 'plain' | 'source'>('desktop')
  const raw = rendered?.html ?? ''
  const prepared = useMemo(() => previewHtml(raw), [raw])
  const images = useQuery(async () => {
    if (format === 'plain' || format === 'source') return {}
    const files = await Promise.allSettled(prepared.digests.map(async (digest) => {
      const data = await call<string>('attachment_inline_preview', { digest })
      await decodeImageData(data)
      return [digest, data] as const
    }))
    return Object.fromEntries(files.flatMap((file) => file.status === 'fulfilled' ? [file.value] : []))
  }, [prepared.digests.join(','), format === 'plain' || format === 'source'])
  const renderedPreview = useMemo(() => previewHtml(raw, images.value), [raw, images.value])
  const previewSize = envelope?.estimatedBytes
  const displaysHtml = format === 'desktop' || format === 'mobile'
  return <section className="studio-preview" aria-label={label}>
    <div className="studio-preview-bar"><h3>{label}</h3><div className="studio-segmented" role="group" aria-label="Preview format">
      {([['desktop', 'Desktop'], ['mobile', 'Mobile'], ['plain', 'Plain text'], ['source', 'HTML source']] as const).map(([kind, text]) =>
        <button key={kind} type="button" aria-pressed={format === kind} onClick={() => setFormat(kind)}>{text}</button>)}
    </div></div>
    {error && <p className="studio-error" role="alert">{error}</p>}
    {rendered ? <>
      <dl className="studio-envelope">
        {envelope?.from && <div><dt>From</dt><dd>{envelope.from}</dd></div>}
        {envelope?.to && <div><dt>To</dt><dd>{envelope.to}</dd></div>}
        {envelope?.replyTo && <div><dt>Reply-to</dt><dd>{envelope.replyTo}</dd></div>}
        <div><dt>Subject</dt><dd><strong>{rendered.subject || 'No subject'}</strong></dd></div>
        {envelope?.signature && <div><dt>Signature</dt><dd>{envelope.signature}</dd></div>}
        {typeof previewSize === 'number' && <div><dt>Estimated MIME size</dt><dd>{displayBytes(previewSize)}</dd></div>}
      </dl>
      {displaysHtml && <><div className="studio-preview-viewport" data-width={format}>
        <iframe title={label + ' HTML'} sandbox="" referrerPolicy="no-referrer" tabIndex={0}
          srcDoc={'<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="' + previewPolicy + '"><body style="background:#fff;color:#232833;overflow-wrap:anywhere">' + renderedPreview.html + '</body>'} />
      </div><p className="studio-preview-note data-muted">Email clients can display the same message differently.</p></>}
      {format === 'plain' && <pre className="studio-plain">{rendered.plain || 'No plain-text body'}</pre>}
      {format === 'source' && <pre className="studio-plain" aria-label="Rendered HTML source">{raw || 'No HTML body'}</pre>}
      {displaysHtml && prepared.remote && <p className="studio-preview-note data-muted">Remote images are blocked in the preview.</p>}
      {displaysHtml && images.value && prepared.digests.some((digest) => !Object.hasOwn(images.value ?? {}, digest)) &&
        <p className="studio-preview-note studio-warning" role="status">An inline image is missing or exceeds the preview limit.</p>}
      {attachments?.length ? <ul className="studio-preview-files" aria-label="Message attachments">{attachments.map((attachment) => {
        const asset = assets?.find((item) => item.digest === attachment.digest)
        return <li key={attachment.digest}><span>{attachment.displayName}</span>{asset && <span className="data-muted">{displayBytes(asset.bytes)}</span>}</li>
      })}</ul> : null}
      {rendered.issues.length > 0 && <ul className="studio-issues studio-error">{rendered.issues.map((issue, index) =>
        <li key={`${issue.code}:${issue.field ?? ''}:${index}`}>{describeIssue(issue, variables)}</li>)}</ul>}
    </> : <p className="studio-preview-empty data-muted">Your personalized message will appear here.</p>}
  </section>
}
