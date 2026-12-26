<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import FigureStudy from './FigureStudy.vue'
const { locale } = useI18n()
const l = (zh:string,en:string) => locale.value === 'en' ? en : zh
const consent = ref(false)
const minors = ref(false)
const guardian = ref(false)
</script>
<template>
  <section class="research">
    <FigureStudy/>
    <div class="stack">
      <article class="card stack">
        <strong>{{ l('变异证据库','Variant evidence') }} · ClinVar</strong>
        <span class="tag gray">{{ l('未接入 · 无个人结论','Not connected · No personal findings') }}</span>
        <div class="small muted">{{ l('需核对数据库版本、许可、参考版本、来源、评审等级和冲突记录。未知状态不等于正常。遗传风险或携带状态需专业确认。','Check release, licence, assembly, sources, review status and conflicts. Unknown is inconclusive. Risk or carrier findings need professional confirmation.') }}</div>
        <details class="small"><summary>{{ l('身高、体重、血型、发色与肤色','Height, weight, blood group, hair and skin colour') }}</summary>
          {{ l('尚无经过验证的预测模块。年龄、环境和适用人群都会影响解释。不能凭少量位点确定临床血型。','No validated prediction module. Age, environment and population matter. A few sites cannot establish a clinical blood type.') }}
        </details>
      </article>
      <article class="card stack">
        <strong>{{ l('亲缘研究 · 授权预检','Relatedness · Consent checklist') }}</strong>
        <label><input type="checkbox" v-model="consent"/> {{ l('每位参与者均知情并自愿授权，未秘密取样','All participants knowingly consented. No covert collection.') }}</label>
        <label><input type="checkbox" v-model="minors" @change="guardian=false"/> {{ l('涉及未成年人','Minors involved') }}</label>
        <label v-if="minors"><input type="checkbox" v-model="guardian"/> {{ l('已取得合法授权并保护儿童权益','Lawful authorization obtained and child welfare safeguarded') }}</label>
        <div class="notice small" aria-live="polite">{{ !consent || (minors && !guardian) ? l('授权条件未满足。请勿收集或导入样本。','Consent incomplete. Do not collect or import samples.') : l('还需核验样本质量、参考版本、可比位点和不确定性。不能用于法律鉴定，有疑问请交正规机构复核。','Quality, assembly, comparable sites and uncertainty still need assessment. No legal identification. Seek accredited review.') }}</div>
        <small class="muted">{{ l('仅演示流程，离开后清空。不读取样本，不计算亲缘关系。','Checklist only. Cleared on exit. No sample access or relatedness calculation.') }}</small>
      </article>
    </div>
  </section>
</template>
<style scoped>
.research { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,340px),1fr));gap:18px;margin-top:18px }
article { padding:20px }
label,summary { cursor:pointer; font-size:14px }
</style>
