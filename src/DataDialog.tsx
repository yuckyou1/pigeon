import { useEffect, useId, useRef, type ReactNode } from 'react'
import { X } from 'lucide-react'

export function DataDialog({ title, onClose, children, wide = false }: {
  title: string; onClose: () => void; children: ReactNode; wide?: boolean
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  const titleId = useId()
  useEffect(() => {
    const element = dialog.current
    const prior = document.activeElement
    element?.showModal()
    return () => {
      element?.close()
      if (prior instanceof HTMLElement && prior.isConnected) prior.focus()
    }
  }, [])
  return <dialog ref={dialog} className={wide ? 'data-dialog data-dialog-wide' : 'data-dialog'} aria-labelledby={titleId}
    onCancel={(event) => { event.preventDefault(); onClose() }}>
    <header className="data-dialog-head"><h2 id={titleId}>{title}</h2>
      <button type="button" className="icon-button" aria-label="Close dialog" onClick={onClose}><X size={17} /></button>
    </header>
    <div className="data-dialog-body">{children}</div>
  </dialog>
}

export function InlineError({ error }: { error: string }) {
  return error ? <p className="data-error" role="alert">{error}</p> : null
}
