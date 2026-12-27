// SPDX-License-Identifier: AGPL-3.0-only
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'

type RecordName = 'SHA256SUMS.txt' | 'GenomeDock-reference.json' | 'GenomeDock-extracted.json'

export function useRecordDownload(name: RecordName) {
  const { locale } = useI18n()
  const requested = ref(false)
  // The WebView/browser controls the final path. A successful click is not a
  // completion event, and another record may have the same suggested name.
  const notice = computed(() =>
    locale.value === 'en'
      ? 'Save requested for ' +
        name +
        '. Check your Downloads folder or browser downloads for the actual name and successful save. Keep same-named records in separate folders.'
      : '已请求保存 ' +
        name +
        '。请在下载目录或浏览器下载列表中确认实际文件名和保存结果。同名记录请分目录保管。',
  )
  function download(text: string) {
    const link = document.createElement('a')
    link.download = name
    const type = name === 'SHA256SUMS.txt' ? 'text/plain;charset=utf-8' : 'application/json'
    const url = URL.createObjectURL(new Blob([text], { type }))
    try {
      link.href = url
      link.click()
    } finally {
      setTimeout(() => URL.revokeObjectURL(url), 1000)
    }
  }
  return { requested, notice, download }
}
