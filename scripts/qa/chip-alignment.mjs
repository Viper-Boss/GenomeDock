// SPDX-License-Identifier: AGPL-3.0-only
// Offline browser → production service → real bcftools. Only public chr21 and synthetic samples.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { execFileSync } from 'node:child_process'
import { connect, digest, required, run, workspace } from './local-session.mjs'

let stage = 'setup'
const step = name => (stage = name)
await run('chip and alignment', async () => {
  const session = workspace()
  const { pub, samtools, env } = session
  const shots = process.env.GD_QA_SHOTS
  if (shots) mkdirSync(shots)
  const ref = join(pub, 'demo.fa')
  const sam = join(pub, 'demo.sam')
  const chip = join(pub, 'demo-wegene.txt')
  step('public GRCh38 chr21')
  const source = required('CHR21')
  const expected = 'd30a2fa4477d7dac982a9bf071be94f6036128d3e5c1202c3fb584b19c49ffb2'
  assert.equal(digest(source), expected)
  copyFileSync(source, ref)
  const seq = readFileSync(ref, 'ascii').replace(/^>chr21\n/, '').replaceAll('\n', '').toUpperCase()
  const md5 = createHash('md5').update(seq).digest('hex')
  assert.equal(md5, '974dc7aec0b755b19f031418fdedf293')
  const runSam = (...args) => execFileSync(samtools, args, { cwd: pub, windowsHide: true, stdio: 'ignore', env })
  runSam('faidx', ref)
  step('synthetic 30-read targets')
  const records = ['@HD\tVN:1.6\tSO:coordinate', '@SQ\tSN:chr21\tLN:' + seq.length + '\tM5:' + md5, '@RG\tID:lane\tSM:synthetic']
  const calls = ['# WeGene synthetic GRCh38 plus strand', '# rsid\tchromosome\tposition\tgenotype\tsource']
  // An optional larger batch makes real pause controls and the local clock observable.
  const slow = process.env.GD_QA_PROGRESS === '1'
  let extra = 0
  if (slow) {
    for (let i = 0; i < 5000; i++) {
      const start = 20000000 + i * 250
      const chunk = seq.slice(start, start + 100)
      if (!/^[ACGT]{100}$/.test(chunk)) continue
      for (let j = 0; j < 30; j++)
        records.push(['control' + i + '_' + j, 16 * (j % 2), 'chr21', start + 1, 60, '100M', '*', 0, 0, chunk, 'I'.repeat(100), 'RG:Z:lane'].join('\t'))
      for (let j = 0; j < 100; j++) {
        calls.push(['control' + extra, 21, start + j + 1, chunk[j].repeat(2), 'direct'].join('\t'))
        extra++
      }
    }
    assert(extra > 400000)
  }
  for (let i = 0; i < 6; i++) {
    const start = 30000000 + i * 300
    const original = seq.slice(start, start + 101)
    assert.match(original, /^[ACGT]{101}$/)
    const base = original[50]
    const alt = base === 'G' ? 'A' : 'G'
    const changed = original.slice(0, 50) + alt + original.slice(51)
    calls.push(['demo' + i, 21, start + 51, base + base, i === 5 ? 'imputed' : 'direct'].join('\t'))
    const depth = [30, 30, 30, 0, 5, 30][i]
    for (let j = 0; j < depth; j++) {
      const read = i === 2 || (i === 1 && j >= 15) ? changed : original
      records.push(['r' + i + '_' + j, 16 * (j % 2), 'chr21', start + 1, 60, '101M', '*', 0, 0, read, 'I'.repeat(101), 'RG:Z:lane'].join('\t'))
    }
  }
  writeFileSync(sam, records.join('\n') + '\n')
  writeFileSync(chip, calls.join('\n') + '\n')
  const inputs = ['bam', 'cram'].map(ext => join(pub, 'demo.' + ext))
  const sources = [ref, sam, chip]
  for (const file of inputs) {
    runSam('view', '-T', ref, '-o', file, sam)
    runSam('index', file)
    sources.push(file, file + (file.endsWith('.bam') ? '.bai' : '.crai'))
  }
  const originals = sources.map(digest)
  const { ctx, base, api, completed, externalRequests } = await connect(session, {}, step, 'zh-CN')
  step('verified reference and registered inputs')
  const imported = await api('/references/import', { path: ref, name: 'GRCh38 chr21 demo' })
  await completed(imported.job.id)
  const { registered } = await api('/files/register', { paths: inputs })
  assert.equal(registered.length, 2)
  const page = await ctx.newPage()
  page.setDefaultTimeout(slow ? 120000 : 30000)
  await page.goto(base + '/kinship', { waitUntil: 'domcontentloaded' })
  await page.click('#kin-mode-chip')
  for (const { format, id } of registered) {
    step(format + ' inputs')
    await page.selectOption('#chip-pair', 'alignment')
    await page.selectOption('#chip-alignment', id)
    await page.selectOption('#chip-reference', imported.reference.id)
    await page.click('#chip-a-pick')
    await page.fill('#picker-path', chip)
    await page.press('#picker-path', 'Enter')
    await page.locator('#picker-path').waitFor({ state: 'hidden' })
    await page.selectOption('#chip-a-assembly', 'GRCh38')
    for (const key of ['a-forward', 'consent-a', 'consent-b', 'distinct', 'adult', 'purpose'])
      await page.check('#chip-' + key)
    step(format + ' review')
    await page.click('#chip-preview')
    await page.locator('#chip-checked').waitFor()
    if (shots) await page.locator('.chip-session > .card').first().screenshot({ path: join(shots, format + '-input.png') })
    if (format === 'bam') await page.check('#chip-checkpoint')
    if (slow && format === 'bam') {
      step('live progress and pause')
      await page.click('#chip-run')
      await page.locator('#chip-pause:enabled').waitFor()
      await page.waitForFunction(() => {
        const bar = document.querySelector('#chip-progress [role=progressbar]')
        const n = Number(bar?.getAttribute('aria-valuenow'))
        return n > 0 && n < Number(bar?.getAttribute('aria-valuemax')) &&
          /\d/.test(document.querySelector('#chip-eta')?.textContent ?? '')
      })
      if (shots) await page.locator('#chip-progress').screenshot({ path: join(shots, 'progress.png') })
      await page.click('#chip-pause')
      await page.locator('#chip-discard').waitFor()
      assert.equal(await page.locator('#chip-report').count(), 0)
      console.log('PASS live progress, estimated time and pause without partial report')
    }
    step(format + ' compare')
    const pending = page.waitForResponse(r => r.url().endsWith('/kinship/chip/compare'))
    await page.click('#chip-run')
    const response = await pending
    assert.equal(response.status(), 200)
    assert.match(response.headers()['cache-control'], /no-store/)
    const data = await response.json()
    assert.deepEqual(data.alignment, { format, uncovered: 1 })
    assert.deepEqual([data.left.imputed, data.wgs.records, data.wgs.low_quality, data.wgs.missing], [1, extra + 5, 1, 1])
    assert.deepEqual([data.comparable, data.ibs0, data.ibs1, data.ibs2], [extra + 3, 1, 1, extra + 1])
    assert.equal(data.resumed, 0)
    assert.deepEqual(data.coverage, [{ chrom: 21, targets: extra + 5, eligible: extra + 3, comparable: extra + 3, uncovered: 1 }])
    assert(!/synthetic|demo-|token|genotype|30000051/.test(JSON.stringify(data)))
    step(format + ' report')
    await page.locator('#chip-report').waitFor()
    const coverage = page.locator('#chip-report .coverage')
    if (!slow) assert((await coverage.innerText()).includes('60%'))
    await coverage.locator('summary').click()
    assert.equal(await coverage.locator('.chromosomes li').count(), 1)
    if (shots) await coverage.screenshot({ path: join(shots, format + '-coverage.png') })
    assert((await page.locator('#chip-report').innerText()).includes(format.toUpperCase()))
    if (shots) await page.locator('#chip-report').screenshot({ path: join(shots, format + '-report.png') })
    const download = page.waitForEvent('download')
    await page.click('#chip-pdf')
    const bytes = readFileSync(await (await download).path())
    assert.equal(bytes.subarray(0, 4).toString(), '%PDF')
    if (shots) writeFileSync(join(shots, format + '-example.pdf'), bytes, { flag: 'wx' })
    await page.click('#kin-clear')
    await page.locator('#chip-report').waitFor({ state: 'hidden' })
    console.log('PASS ' + format + ' GRCh38 chr21 shared sites, exclusions, local PDF and clear')
  }
  step('originals and network')
  assert.deepEqual(sources.map(digest), originals)
  assert.equal(externalRequests(), 0)
}, () => stage)
