// SPDX-License-Identifier: AGPL-3.0-only
// Run with Node 22+: node scripts/qa/personal-workspace.mjs
// Set GD_QA_SERVER (compiled with the current web app), GD_QA_SAMTOOLS,
// GD_QA_CHROMIUM (browser binary), GD_QA_PLAYWRIGHT (installed module directory).
// Optional offline favorite review requires both GD_QA_CHR21 and GD_QA_BCFTOOLS.
// No package installation, external resources, existing workspace or user data.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync, copyFileSync, statSync } from 'node:fs'
import { join, basename } from 'node:path'
import { connect, digest, required, run, workspace } from './local-session.mjs'

let stage = 'environment',
  root

function fixtures(pub, samtools, env) {
  const seq = 'ACGTTAGC'.repeat(8)
  const md5 = createHash('md5').update(seq).digest('hex')
  const ref = join(pub, 'private-fixture.fa'),
    sam = join(pub, 'private-fixture.sam'),
    bam = join(pub, 'private-fixture.bam')
  const second = join(pub, 'private-replicate.bam'),
    vcf = join(pub, 'private-calls.vcf')
  writeFileSync(ref, '>chrQA\n' + seq + '\n')
  const reads = [
    [1, 10],
    [3, 4],
    [10, 5, 1024],
    [10, 5, 2048],
    [15, 7],
    [15, 7],
    [23, 11],
    [23, 11],
  ]
  const rows = reads.map(([pos, len, flag = 0], i) =>
    [
      'private-read' + i,
      flag,
      'chrQA',
      pos,
      60,
      len + 'M',
      '*',
      0,
      0,
      seq.slice(pos - 1, pos - 1 + len),
      'I'.repeat(len),
    ].join('\t'),
  )
  writeFileSync(
    sam,
    '@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:chrQA\tLN:64\tM5:' + md5 + '\n' + rows.join('\n') + '\n',
  )
  writeFileSync(
    vcf,
    '##fileformat=VCFv4.2\n##contig=<ID=chrQA,length=64>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchrQA\t1\t.\tA\tT\t60\tPASS\t.\n',
  )
  for (const args of [
    ['view', '-b', '-o', bam, sam],
    ['index', bam],
  ])
    execFileSync(samtools, args, { stdio: 'ignore', cwd: pub, env, windowsHide: true, timeout: 15000 })
  copyFileSync(bam, second) // a second registration intentionally missing its index
  return { ref, bam, second, vcf }
}

async function download(page, button, name) {
  const [item] = await Promise.all([page.waitForEvent('download'), button.click()])
  assert.equal(item.suggestedFilename(), name)
  const file = join(root, name)
  await item.saveAs(file)
  return readFileSync(file, 'utf8')
}

// Local Broad assembly38 v0 chr21 only. No reference bases are bundled.
// The file digest includes the FASTA header and LF wrapping at 100 columns.
const fastaSha = 'd30a2fa4477d7dac982a9bf071be94f6036128d3e5c1202c3fb584b19c49ffb2'
const sequenceM5 = '974dc7aec0b755b19f031418fdedf293'
function checkedReference(input, pub) {
  assert.equal(statSync(input).size, 47177090)
  const raw = readFileSync(input)
  assert.equal(createHash('sha256').update(raw).digest('hex'), fastaSha)
  const seq = raw.toString('ascii', 7).replaceAll('\n', '').toUpperCase()
  assert.equal(seq.length, 46709983)
  assert.equal(createHash('md5').update(seq).digest('hex'), sequenceM5)
  const path = join(pub, 'public-reference.fa')
  writeFileSync(path, raw)
  const offset = 20000000 + seq.slice(20000000).search(/[ACGT]{5000}/)
  assert(offset >= 20000000)
  const sites = Array.from({ length: 12 }, (_, i) => {
    const pos = offset + 175 + 130 * i
    const reference = seq[pos - 1]
    return { kind: 'variant', chr: 'chr21', pos, reference, alt: 'ACGT'.replace(reference, '')[i % 3] }
  })
  return { path, sites, input }
}

function syntheticCalls(pub, bcftools, env, sites) {
  const raw = join(pub, 'private-test.vcf'),
    vcf = raw + '.gz'
  const lines = [
    '##fileformat=VCFv4.2',
    '##contig=<ID=chr21,length=46709983,md5=' + sequenceM5 + '>',
    '##FILTER=<ID=q10,Description="Fixture filter">',
    '##FORMAT=<ID=GT,Number=1,Type=String,Description="Genotype">',
    '##FORMAT=<ID=DP,Number=1,Type=Integer,Description="Depth">',
    '##FORMAT=<ID=GQ,Number=1,Type=Integer,Description="Quality">',
    '##FORMAT=<ID=AD,Number=R,Type=Integer,Description="AD">',
    '#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tPRIVATE_SAMPLE',
  ]
  // Multi-allelic, absent, filtered, no-call and ambiguous records.
  const genotypes = ['0/1', '1/1', '0/1', '0/1', '1|2', '0/0', '0/1', './.', '0/1', '0/1', '0/1']
  for (const [i, gt] of genotypes.entries()) {
    const { pos, reference, alt } = sites[i]
    const alts = i === 4 ? 'ACGT'.replace(reference, '').replace(alt, '')[0] + ',' + alt : alt
    const call = gt + ':31:55:' + (i === 4 ? '2,15,14' : '16,15')
    const line = [
      'chr21',
      pos,
      'SYNTHETIC',
      reference,
      alts,
      60,
      i === 6 ? 'q10' : 'PASS',
      '.',
      'GT:DP:GQ:AD',
      call,
    ].join('\t')
    lines.push(line)
    if (i === 8) lines.push(line)
  }
  writeFileSync(raw, lines.join('\n') + '\n')
  for (const args of [
    ['view', '-Oz', '-o', vcf, raw],
    ['index', '-t', vcf],
  ])
    execFileSync(bcftools, args, { stdio: 'ignore', cwd: pub, env, windowsHide: true, timeout: 15000 })
  return vcf
}

function syntheticEvidence(pub, sites, latest) {
  const path = join(pub, latest ? 'later.vcf' : 'earlier.vcf')
  const lines = [
    '##fileformat=VCFv4.1',
    '##fileDate=' + (latest ? '20261001' : '20260101'),
    '##source=ClinVar',
    '##reference=GRCh38',
    '#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO',
  ]
  for (const [i, s] of sites.slice(0, 11).entries()) {
    if (i === (latest ? 2 : 1) || i === 4) continue
    const evidence =
      i === 0 && !latest
        ? 'Conflicting_classifications_of_pathogenicity;CLNSIGCONF=Conflict;CLNREVSTAT=criteria_provided'
        : 'Uncertain_significance;CLNREVSTAT=criteria_provided,_multiple_submitters,_no_conflicts'
    lines.push(
      [
        '21',
        s.pos,
        123 + i,
        s.reference,
        s.alt,
        '.',
        '.',
        'ALLELEID=' + (i + 1) + ';CLNSIG=' + evidence + ';CLNDN=Demo_' + i,
      ].join('\t'),
    )
  }
  writeFileSync(path, lines.join('\n') + '\n')
  return path
}

function staticHtml(html) {
  assert(!/<script|<iframe|<object|<embed|https?:|@import|url\s*\(|\s(?:src|href|on\w+)\s*=/i.test(html))
  assert(html.includes("default-src 'none'") && html.includes("connect-src 'none'"))
}

async function favorites({ reference, bcftools, pub, env, api, completed, page, base, fit }) {
  stage = 'public reference import'
  const { sites, path, input } = reference
  const r = await api('/references/import', { path, name: 'GRCh38 chr21' })
  await completed(r.job.id)
  stage = 'synthetic VCF and evidence'
  const vcf = syntheticCalls(pub, bcftools, env, sites)
  const sources = [false, true].map((latest) => syntheticEvidence(pub, sites, latest))
  const files = [vcf, vcf + '.tbi', ...sources]
  const original = files.map(digest)
  const [vc] = (await api('/files/register', { paths: [vcf] })).registered
  const [from, to] = original.slice(2)
  for (const [n, source] of sources.entries()) {
    const job = await api('/jobs', {
      kind: 'clinvar_import',
      clinvar_path: source,
      clinvar_checksum: original[2 + n],
    })
    await completed(job.id)
  }
  stage = 'favorite review API'
  const profile = (action, fields) => api('/profiles', { action, ...fields })
  const { id } = await profile('create', {
    alias: 'private-profile',
    vcf: vc.id,
    reference_id: r.reference.id,
    consent: true,
  })
  for (const [i, site] of sites.entries()) {
    const target = i === 9 ? { ...site, reference: site.alt, alt: site.reference } : site
    await profile('save', { id, target, body: 'private-note', favorite: true })
  }
  assert.equal((await profile('review_info', { id })).assembly, 'GRCh38')
  const response = await profile('review_favorites', { id, from, to })
  const safe = (text) => {
    for (const token of ['private-', 'PRIVATE_SAMPLE', 'SYNTHETIC', basename(root), id, vc.id, path, vcf])
      assert(!text.includes(token))
  }
  safe(JSON.stringify(response))
  assert.deepEqual(
    response.rows.map((row) => row.status),
    [
      'ok',
      'ok',
      'ok',
      'ok',
      'ok',
      'not_called',
      'filtered',
      'unsupported',
      'unsupported',
      'unverified',
      'ok',
      'not_called',
    ],
  )
  assert(response.rows[0].before[0].conflict && !response.rows[0].after[0].conflict)
  assert(
    response.rows
      .filter((row) => row.status !== 'ok')
      .every((row) => !row.before.length && !row.after.length),
  )
  stage = 'favorite review UI'
  await page.goto(base + '/personal?tab=watch', { waitUntil: 'domcontentloaded' })
  for (const [field, value] of [
    ['profile', id],
    ['from', from],
    ['to', to],
  ])
    await page.selectOption('#wr-' + field, value)
  await page.click('#wr-submit')
  await page.waitForSelector('#wr-results')
  for (const [key, count] of Object.entries({ all: 12, changed: 3, same: 2, missing: 1, skipped: 6 })) {
    assert.equal(await page.locator('#wr-filter-' + key + ' b').innerText(), String(count))
  }
  await page.click('#wr-filter-changed')
  await page.locator('button[data-review-row]').first().click()
  assert.equal(await page.locator('button[data-review-row]').count(), 3)
  await fit('.watch')
  stage = 'favorite report confirmation'
  await page.click('#wr-print')
  await page.click('#wr-cancel')
  assert.equal(await page.locator('#wr-confirm').count(), 0)
  await page.click('#wr-print')
  const html = await download(page, page.locator('#wr-confirm'), 'GenomeDock-Review.html')
  staticHtml(html)
  safe(html)
  for (const [i, s] of sites.entries()) assert.equal(html.includes('chr21:' + s.pos), i < 3)
  await page.click('#wr-filter-skipped')
  assert.equal(await page.locator('button[data-review-row]').count(), 6)
  await fit('.watch')
  assert.deepEqual(files.map(digest), original)
  assert.equal(digest(path), fastaSha)
  assert.equal(digest(input), fastaSha)
  console.log('PASS synthetic favorite review, filters, changed-only offline HTML and unchanged inputs')
}

async function main() {
  const session = workspace()
  const { pub, samtools, env } = session
  root = session.root
  stage = 'optional reference verification'
  const review = !!(process.env.GD_QA_CHR21 || process.env.GD_QA_BCFTOOLS)
  const bcftools = review ? required('BCFTOOLS') : undefined
  const reference = review ? checkedReference(required('CHR21'), pub) : undefined
  stage = 'synthetic BAM'
  const f = fixtures(pub, samtools, env)
  const original = Object.values(f).map(digest)
  const { ctx, base, api, completed, externalRequests } = await connect(
    session,
    bcftools ? { GENOMEDOCK_BCFTOOLS: bcftools } : {},
    (name) => {
      stage = name
    },
  )
  let errors = 0,
    downloads = 0
  const annual = (year) => api('/genome/year-review', { year })
  stage = 'empty year'
  const initial = await annual(null)
  assert.equal(initial.months.length, 12)
  assert(initial.months.every((m) => !m.files && !m.completed))
  await api('/genome/year-review', { year: initial.current_year + 1 }, 'POST', true)
  stage = 'reference import'
  const ref = await api('/references/import', { path: f.ref, name: 'private-reference' })
  await completed(ref.job.id)
  stage = 'register synthetic files'
  const paths = [f.bam, f.second, f.vcf]
  const list = await api('/files/register', { paths })
  assert.equal(list.registered.length, 3)
  const [first, second] = list.registered
  const query = { reference_id: ref.reference.id, chrom: 'chrQA', start: 1, end: 33, threshold: 2 }
  const endpoint = '/files/' + first.id + '/coverage-gaps'
  stage = 'depth boundary checks'
  await api('/files/' + second.id + '/coverage-gaps', query, 'POST', true)
  await api(endpoint, { ...query, start: 0 }, 'POST', true)
  await api(endpoint, { ...query, threshold: 0 }, 'POST', true)
  stage = 'per-base depth'
  const scan = await api(endpoint, query)
  const expected = [1, 1, 2, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 2, 2, 2, 2, 2, 2, 2, 0, ...Array(11).fill(2)]
  assert.deepEqual(scan.depths, expected)
  assert.deepEqual(
    scan.gaps.map((g) => [g.start, g.end, g.min_depth, g.zero_bases]),
    [
      [1, 2, 1, 0],
      [7, 14, 0, 4],
      [22, 22, 0, 1],
    ],
  )
  assert.deepEqual([scan.low_bases, scan.zero_bases, scan.longest_gap], [11, 5, 8])
  assert.equal(scan.mean_depth, expected.reduce((a, b) => a + b, 0) / 33)
  assert.deepEqual((await api(endpoint, { ...query, start: 22, end: 22 })).depths, [0])
  stage = 'task aggregation'
  for (const file of [first, second]) {
    const job = await completed((await api('/jobs', { kind: 'sha256', file_id: file.id })).id)
    assert.equal(job.result.sha256, original[1])
  }
  assert.equal(
    (await completed((await api('/jobs', { kind: 'quickcheck', file_id: first.id })).id)).result.passed,
    true,
  )
  const report = await annual(initial.current_year)
  assert.deepEqual(report.verification, { hashed: 2, alignments: 2, passed: 1, failed: 0 })
  assert.equal(report.excluded_jobs + report.excluded_files, 0)
  assert.deepEqual(Object.fromEntries(report.formats.map((f) => [f.format, f.count])), { bam: 2, vcf: 1 })
  assert.deepEqual(Object.fromEntries(report.tasks.map((t) => [t.kind, t.count])), {
    reference_import: 1,
    sha256: 2,
    quickcheck: 1,
  })
  assert.equal(
    report.months.reduce((n, m) => n + m.completed, 0),
    4,
  )
  assert.equal(
    report.months.reduce((n, m) => n + m.files, 0),
    3,
  )
  assert.equal(
    report.months.reduce((n, m) => n + m.bytes, 0),
    paths.reduce((n, p) => n + statSync(p).size, 0),
  )
  const safe = (text) => {
    for (const marker of [basename(root), 'private-', 'chrQA', ...original, first.id, ref.reference.id])
      assert(!text.includes(marker))
  }
  safe(JSON.stringify(report))
  console.log('PASS local depth, bounds, SHA-256, quickcheck and UTC aggregation')

  stage = 'coverage page'
  const page = await ctx.newPage()
  page.setDefaultTimeout(10000)
  page.on('pageerror', () => errors++)
  page.on('download', () => downloads++)
  const get = (selector) => page.locator(selector)
  const visible = async (selector) => get(selector).first().waitFor({ state: 'visible' })
  const fit = async (selector) => {
    for (const width of [390, 1380]) {
      await page.setViewportSize({ width, height: 900 })
      await page.evaluate(
        () => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok()))),
      )
      assert(
        await get(selector).evaluate(
          (el) =>
            el.scrollWidth <= el.clientWidth + 1 &&
            document.documentElement.scrollWidth <= window.innerWidth + 1,
        ),
      )
    }
  }
  await page.goto(base + '/personal?tab=coverage', { waitUntil: 'domcontentloaded' })
  const selectors = get('.gaps select')
  await selectors.nth(0).selectOption(first.id)
  await selectors.nth(1).selectOption(ref.reference.id)
  await selectors.nth(2).selectOption('chrQA')
  const fields = get('.gaps .coords input')
  await fields.nth(1).fill('33')
  await fields.nth(2).fill('2')
  await get('.gaps [type=submit]').click()
  await visible('.gaps .run')
  assert.equal(await get('.gaps .run').count(), 3)
  await get('.gaps .run').first().click()
  assert.equal(await get('.gaps .plot button').count(), 2)
  stage = 'BED confirmation and filtering'
  await get('#bed-export').click()
  await visible('#bed-warning')
  await get('#bed-cancel').click()
  assert.equal(downloads, 0)
  await get('#bed-export').click()
  await get('.gaps [type=checkbox]').check()
  assert.equal(await get('#bed-confirm').count(), 0)
  assert.equal(await get('.gaps .run').count(), 2)
  await get('#bed-export').click()
  const bed = await download(page, get('#bed-confirm'), 'GenomeDock-Coverage.bed')
  assert.equal(bed, 'chrQA\t6\t14\nchrQA\t21\t22\n')
  await get('.gaps [type=checkbox]').uncheck()
  await get('#bed-export').click()
  const full = await download(page, get('#bed-confirm'), 'GenomeDock-Coverage.bed')
  assert.equal(full, 'chrQA\t0\t2\n' + bed)
  stage = 'coverage layout'
  await fit('.gaps')
  await fields.nth(2).fill('1')
  assert.equal(await get('#bed-export').count(), 0)
  console.log('PASS local coverage UI, BED3 filtering, cancellation, zoom and mobile layout')
  stage = 'annual page'
  await page.goto(base + '/personal?tab=annual', { waitUntil: 'domcontentloaded' })
  await visible('.annual .trend')
  safe(await get('.annual').innerText())
  assert.equal(await get('.annual .month').count(), 12)
  assert.equal(await get('.annual .month:disabled').count(), 11 - new Date(report.generated_at).getUTCMonth())
  assert.deepEqual(
    await get('.annual .totals b')
      .allTextContents()
      .then((v) => [v[0], v[2], v[3]]),
    ['3', '4', '0'],
  )
  const selected = get('.annual .month').nth(report.months.findIndex((m) => m.files))
  await selected.focus()
  await selected.press('Enter')
  assert.equal(await selected.getAttribute('aria-pressed'), 'true')
  stage = 'annual layout'
  await fit('.annual')
  stage = 'annual printable HTML'
  const print = get('.annual').getByRole('button', { name: 'Export for print' })
  await print.click()
  await visible('#annual-warning')
  await get('.annual').getByRole('button', { name: 'Cancel', exact: true }).click()
  assert.equal(downloads, 2)
  await print.click()
  const html = await download(page, get('[aria-describedby=annual-warning]'), 'GenomeDock-Annual.html')
  safe(html)
  assert.equal(downloads, 3)
  staticHtml(html)
  assert(html.includes('Quickcheck passed') && html.includes('BAM') && html.includes('VCF'))
  if (reference) await favorites({ reference, bcftools, pub, env, api, completed, page, base, fit })
  else console.log('SKIP optional favorite review (set GD_QA_CHR21 and GD_QA_BCFTOOLS)')
  stage = 'offline and read-only invariants'
  assert.equal(downloads, reference ? 4 : 3)
  assert.deepEqual(Object.values(f).map(digest), original)
  assert.equal(externalRequests(), 0)
  assert.equal(errors, 0)
  console.log('PASS annual UI, offline printable HTML, unchanged inputs and no external browser requests')
}

await run('personal-workspace', main, () => stage)
