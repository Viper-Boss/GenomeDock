// SPDX-License-Identifier: AGPL-3.0-only
// Classic script inside an opaque, network-denied frame. Never load sessions.
'use strict'
// IGV derives the right edge from bases-per-pixel times viewport width.
// At some widths an integer end becomes, for example, 120.00000000000001.
// Require the exact contig and left edge, allowing only float round-off.
function sameLocus(actual, expected) {
  if (typeof actual !== 'string' || typeof expected !== 'string') return false
  if (actual === expected) return true
  const cut = expected.lastIndexOf('-') + 1
  if (!cut || !actual.startsWith(expected.slice(0, cut))) return false
  const suffix = actual.slice(cut)
  if (!/^\d{1,10}\.\d{1,20}$/.test(suffix)) return false
  const end = Number(expected.slice(cut))
  return Number.isSafeInteger(end) && end > 0 && end <= 0xffffffff &&
    Math.abs(Number(suffix) - end) <= Number.EPSILON * end * 2
}
document.addEventListener(
  'contextmenu',
  (event) => {
    event.preventDefault()
    event.stopImmediatePropagation()
  },
  true,
)
window.addEventListener(
  'message',
  async (event) => {
    if (event.source !== parent || event.data?.type !== 'gd:window') return
    const { locus, bam, fasta, genes, variants, marks, en } = event.data
    const tracks = [
      {
        type: 'alignment',
        format: 'bam',
        indexed: false,
        name: en ? 'Reads' : '比对读段',
        url: 'data:application/octet-stream;base64,' + bam,
        showCoverage: true,
        showAlignments: true,
        height: 205,
        coverageTrackHeight: 60,
        showAllBases: false,
        samplingDepth: 200,
        visibilityWindow: 50000,
      },
    ]
    if (marks?.length)
      tracks.push({
        type: 'annotation',
        name: en ? 'My marks' : '我的标记',
        features: marks,
        color: '#285ed5',
        displayMode: 'EXPANDED',
        autoHeight: false,
        height: 55,
      })
    if (genes)
      tracks.push({
        type: 'annotation',
        name: en ? 'Genes' : '基因注释',
        features: genes.features,
        color: '#078a77',
        displayMode: 'EXPANDED',
        height: 95,
      })
    if (variants)
      tracks.push({
        type: 'annotation',
        name: en ? 'Variants' : '变异位点',
        features: variants.features,
        color: '#b05dce',
        displayMode: 'EXPANDED',
        height: 55,
      })
    try {
      const browser = await window.igv.createBrowser(document.getElementById('igv'), {
        reference: {
          id: 'local',
          name: 'Local',
          fastaURL: 'data:application/octet-stream;base64,' + fasta,
          indexed: false,
        },
        loadDefaultGenomes: false,
        genomeList: [],
        locus,
        tracks,
        showGearColumn: false,
        showTrackDragHandles: false,
        showNavigation: false,
        showIdeogram: false,
        showControls: false,
        showTrackLabels: true,
        showCenterGuide: true,
        showSequence: true,
        queryParametersSupported: false,
        enableWebSocket: false,
        minimumBases: 1,
      })
      // IGV otherwise keeps bases-per-pixel when the surrounding layout
      // changes, exposing a range beyond the supplied reference sequence.
      const fit = async () => {
        await browser.search(locus)
        if (!sameLocus(browser.currentLoci(), locus)) throw Error('Window unavailable')
      }
      await fit()
      let timer
      window.addEventListener('resize', () => {
        clearTimeout(timer)
        timer = setTimeout(() => fit().catch(() => parent.postMessage('gd:error', '*')), 120)
      })
      parent.postMessage('gd:painted', '*')
    } catch {
      parent.postMessage('gd:error', '*')
    }
  },
  { once: true },
)
parent.postMessage('gd:ready', '*')
