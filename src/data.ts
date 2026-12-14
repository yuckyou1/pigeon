import { invoke } from '@tauri-apps/api/core'

export const call = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(command, args)

export function message(error: unknown): string {
  const messages: Record<string, string> = {
    invalid_input: 'Review the selected options and try again.',
    invalid_email: 'Enter one valid email address.',
    invalid_field: 'Check the field values and their formats.',
    conflict: 'This entry already exists or changed while you were editing. Refresh and try again.',
    not_found: 'This item is no longer available.',
    unavailable: 'The local workspace is unavailable. Check workspace health in Settings.',
    busy: 'The workspace is busy. Try again when the current operation finishes.',
    file_access: 'Pigeon could not open or write the selected file.',
    unsupported_file: 'Choose a supported file format.',
    malformed_file: 'Pigeon could not read the file. Check its format and try a fresh copy.',
    file_limit: 'This operation exceeds a workspace or file limit.',
    cancelled: 'Cancelled. No pending changes were applied.',
    preview_required: 'Preview the current mapping and options before importing.',
    credential_unavailable: 'The operating system credential store is unavailable. Restore access and retry.',
    credential_required: 'Enter a password for the selected server.',
    cleanup_pending: 'Credential cleanup is pending. Restore access to the credential store and retry cleanup.',
    dns: 'The server name could not be resolved.',
    connect: 'Pigeon could not reach the server. Check its hostname and port.',
    timeout: 'The connection test timed out.',
    tls: 'TLS verification failed. Check the hostname, certificate and security mode.',
    upgrade_required: 'The server did not complete the required STARTTLS upgrade.',
    authentication: 'The server rejected authentication. Check the password and provider requirements.',
    mailbox: 'The server did not allow read-only access to INBOX.',
    protocol: 'The server returned an unexpected protocol response.',
  }
  return typeof error === 'string' && Object.hasOwn(messages, error)
    ? messages[error]!
    : 'Pigeon could not finish this operation. Try again.'
}
