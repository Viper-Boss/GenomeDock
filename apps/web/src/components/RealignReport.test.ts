// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it } from 'vitest'
import { createApp } from 'vue'
import RealignReport from './RealignReport.vue'
import { i18n } from '../i18n'

it('compares primary rates in points and never reports a single-end pairing rate', () => {
  const before = {primary:10,mapped:9,unmapped:1,paired:0,proper:0,singletons:0,supplementary:1}
  const after = {...before,mapped:7,unmapped:3}
  const host=document.createElement('div')
  const app=createApp(RealignReport,{result:{
    quality:{before,after},resources:{threads:3,sort_mib:256,batch_mb:16,estimated_mib:1800},
  }}).use(i18n)
  i18n.global.locale.value='en'
  app.mount(host)
  try {
    expect(host.textContent).toContain('90.00%')
    expect(host.textContent).toContain('-20.00 pp')
    expect(host.querySelector('[role=status]')?.textContent).toContain('Mapping decreased')
    expect(host.textContent).toContain('Properly paired——')
    expect(host.textContent).toContain('3 workers')
  } finally {app.unmount()}
})
