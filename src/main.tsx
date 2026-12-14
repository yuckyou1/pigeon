import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import './styles.css'
import './data.css'
import './studio/studio.css'
import './delivery/delivery.css'
import './lifecycle/lifecycle.css'
import './operations/operations.css'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
