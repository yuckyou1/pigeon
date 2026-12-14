import { crc32 } from 'node:zlib'
import { mkdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

function archive(entries) {
  const files = [], directory = []
  let offset = 0, directoryBytes = 0
  for (const [filename, text] of Object.entries(entries)) {
    const name = Buffer.from(filename)
    const data = Buffer.from(text)
    const local = Buffer.alloc(30)
    local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4)
    local.writeUInt32LE(crc32(data), 14); local.writeUInt32LE(data.length, 18); local.writeUInt32LE(data.length, 22)
    local.writeUInt16LE(name.length, 26); files.push(local, name, data)
    const record = Buffer.alloc(46)
    record.writeUInt32LE(0x02014b50, 0); record.writeUInt16LE(20, 4); record.writeUInt16LE(20, 6)
    record.writeUInt32LE(crc32(data), 16); record.writeUInt32LE(data.length, 20); record.writeUInt32LE(data.length, 24)
    record.writeUInt16LE(name.length, 28); record.writeUInt32LE(offset, 42); directory.push(record, name)
    offset += local.length + name.length + data.length; directoryBytes += record.length + name.length
  }
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(directory.length / 2, 8); end.writeUInt16LE(directory.length / 2, 10)
  end.writeUInt32LE(directoryBytes, 12); end.writeUInt32LE(offset, 16)
  return Buffer.concat([...files, ...directory, end])
}

export async function fixture(directory, count, schoolRows = [
  ['Email Address', 'School Name', 'First Name', 'Phone', 'Location'],
  ['office@annapurna.example.test', 'Annapurna Model School', 'Asha', '01-555-0101', 'काठमाडौँ'],
  ['principal@triveni.example.test', 'Triveni Learning Centre', 'Ravi', '01-555-0102', 'भक्तपुर'],
  ['OFFICE@ANNAPURNA.EXAMPLE.TEST', 'Duplicate school', 'Asha', '', 'Kathmandu'],
  ['bad-address', 'Malformed example', '', '', ''],
  ['', 'Missing address example', '', '', ''],
]) {
  await mkdir(directory, { recursive: true })
  const escape = (s) => s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
  const rows = schoolRows.map((cells, i) => '<row r="' + (i + 1) + '">' +
    cells.map((cell, col) => '<c r="' + String.fromCharCode(65 + col) + (i + 1) + '" t="inlineStr"><is><t>' + escape(cell) + '</t></is></c>').join('') + '</row>').join('')
  const excel = path.join(directory, 'synthetic-schools.xlsx')
  await writeFile(excel, archive({
    '[Content_Types].xml': '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
    '_rels/.rels': '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
    'xl/workbook.xml': '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Schools" sheetId="1" r:id="rId1"/></sheets></workbook>',
    'xl/_rels/workbook.xml.rels': '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
    'xl/worksheets/sheet1.xml': '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:E' + schoolRows.length + '"/><sheetData>' + rows + '</sheetData></worksheet>',
  }))
  const csv = path.join(directory, 'synthetic-schools.csv')
  await writeFile(csv, schoolRows.map((row) => row.join(',')).join('\n') + '\n')
  if (count) {
    const rows = Array.from({ length: count }, (_, i) => 'benchmark' + String(i).padStart(5, '0') + '@example.test,School ' + i)
    await writeFile(path.join(directory, 'benchmark-' + count + '.csv'), 'Email,Organization\n' + rows.join('\n') + '\n')
  }
  return { excel, csv }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const directory = path.resolve(process.argv[2] ?? 'test-results/phase-2-native/fixtures')
  const count = Number(process.argv[3] ?? 0)
  if (![0, 100, 1_000, 10_000, 50_000].includes(count)) throw new Error('Choose 100, 1000, 10000 or 50000 rows.')
  console.log(await fixture(directory, count))
}
