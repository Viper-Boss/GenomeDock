// SPDX-License-Identifier: AGPL-3.0-only
// Classic script inside an opaque, network-denied frame. Never load sessions.
'use strict'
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
    const { locus, bam, fasta, genes, variants, en } = event.data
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
        if (browser.currentLoci() !== locus) throw Error('Window unavailable')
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
