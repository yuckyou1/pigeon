import { readFile, unlink, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { chromium } from '@playwright/test'
import { exec } from './studio-native-support.mjs'

const folder = path.resolve(process.argv[2] ?? '')
const ffmpeg = process.env.PIGEON_FFMPEG
if (!process.argv[2] || !ffmpeg) throw new Error('Provide a reviewed synthetic screenshot directory and PIGEON_FFMPEG.')

const chapters = [
  ['public-light-overview.png', 'Open the workspace', 'Overview shows the workspace and whether dispatch is suspended.'],
  ['light-controlled-mail-account.png', 'Set up a mailbox', 'Configure a compatible account and verify both connections.'],
  ['light-signature-studio.png', 'Create a sender signature', 'Choose a preset and preview the sign-off before saving it.'],
  ['light-brand-profile.png', 'Reuse your company details', 'Save the company name, accent colors, and logo in a branding profile.'],
  ['light-synthetic-school-contacts.png', 'Import a contact list', 'Map the source columns and review the imported contacts.'],
  ['light-personalized-proposal.png', 'Compose and personalize', 'Write the message, review the resolved greeting, and attach the PDF.'],
  ['light-mobile-preview.png', 'Preview a narrower screen', 'Check the content on desktop and mobile and review the text alternative.'],
  ['dark-outreach-outcomes.png', 'Review the campaign', 'Check the prepared audience and reviewed delivery results.'],
  ['public-dark-inbox.png', 'Review replies and follow-ups', 'A confirmed human reply stops the correlated follow-up.'],
]

const frames = []
const browser = await chromium.launch({ headless: true })
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 })
  await page.route('**/*', (route) => route.abort())
  await page.setContent('<!doctype html><meta charset="utf-8"><style>' +
    'body{margin:0;background:#141922;color:#f3f5fd;font:16px system-ui,sans-serif}' +
    'header{padding:20px 34px 12px;border-bottom:1px solid #383f50;display:flex;align-items:center;gap:24px}' +
    'header span{color:#acbdff;font-weight:650}h1{font-size:25px;margin:0}p{margin:4px 0;color:#c9d2e5}' +
    'main{display:grid;place-items:center;height:674px;padding:12px 25px;box-sizing:border-box}' +
    'img{display:block;max-width:100%;max-height:650px;object-fit:contain;border:1px solid #4b566b}' +
    '</style><header><span>Pigeon</span><div><h1></h1><p></p></div></header><main><img alt=""></main>')
  for (const [file, title, description] of chapters) {
    const data = 'data:image/png;base64,' + (await readFile(path.join(folder, file))).toString('base64')
    await page.evaluate(async ({ data, title, description }) => {
      document.querySelector('h1').textContent = title
      document.querySelector('p').textContent = description
      const image = document.querySelector('img')
      image.src = data
      await image.decode()
    }, { data, title, description })
    const frame = await page.screenshot({ type: 'jpeg', quality: 85, animations: 'disabled' })
    for (let index = 0; index < 40; index++) frames.push(frame)
  }
} finally {
  await browser.close()
}

const sequence = path.join(folder, 'release-demo-frames.jpg')
await writeFile(sequence, Buffer.concat(frames), { flag: 'wx' })
try {
  await exec(ffmpeg, ['-y', '-f', 'image2pipe', '-framerate', '5', '-i', sequence, '-an', '-c:v', 'libvpx-vp9',
    '-b:v', '450k', '-pix_fmt', 'yuv420p', path.join(folder, 'pigeon-0.2.0-beta.1-demo.webm')])
} finally {
  await unlink(sequence)
}
console.log(chapters.length * 8 + '-second synthetic product walkthrough created.')
