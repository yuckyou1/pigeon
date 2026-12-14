import { useCallback, useId, useState } from 'react'
import { CirclePause, OctagonX } from 'lucide-react'
import { call, message } from '../data'
import { useLive, type Control } from './model'

export function DispatchControl() {
  const read = useCallback(() => call<Control>('delivery_status'), [])
  const status = useLive('dispatch', read, 1800)
  const [confirm, setConfirm] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const panelId = useId()

  async function setSuspended(suspended: boolean) {
    setBusy(true)
    setError('')
    try {
      await call('delivery_set_suspended', { suspended, confirmed: !suspended })
      status.refresh()
      setConfirm(false)
    } catch (failure) { setError(message(failure)) }
    finally { setBusy(false) }
  }
  if (!status.value && !error) return null
  const paused = status.value?.suspended || status.value?.workerFault
  return <div className="delivery-stop">
    <button type="button" className={'data-button' + (paused ? '' : ' data-danger')} disabled={busy}
      aria-expanded={paused ? confirm : undefined}
      aria-controls={confirm || error ? panelId : undefined}
      onClick={() => paused ? setConfirm(!confirm) : void setSuspended(true)}>
      {paused ? <CirclePause size={14} aria-hidden="true" /> : <OctagonX size={14} aria-hidden="true" />}
      {paused ? 'Dispatch suspended' : 'Emergency stop'}
    </button>
    {(confirm || error) && <div id={panelId} className="delivery-stop-panel panel">
      {error && <p className="studio-error" role="alert">{error}</p>}
      {status.value?.workerFault ? <p>Dispatch stopped after a workspace error. Restart Pigeon to recover pending attempts.</p> :
        <><p>Resume eligible submissions while Pigeon is open, awake and online.</p>
          <button type="button" className="data-button data-primary" disabled={busy} onClick={() => void setSuspended(false)}>Resume dispatch</button></>}
    </div>}
  </div>
}
