<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import ClinvarEvidence from './ClinvarEvidence.vue'
import ClinvarLibrary from './ClinvarLibrary.vue'
import FigureStudy from './FigureStudy.vue'
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
</script>
<template>
  <ClinvarLibrary />
  <div class="card"><ClinvarEvidence /></div>
  <section class="research">
    <FigureStudy />
    <div class="stack">
      <article class="card stack">
        <strong>{{ l('常见遗传特征', 'Common inherited traits') }}</strong>
        <span class="muted">{{
          l('了解血型、发色和眼睛颜色的遗传背景。', 'Explore the genetics of blood groups, hair and eye colour.')
        }}</span>
        <router-link to="/traits">{{ l('查看遗传特征', 'Explore traits') }} →</router-link>
      </article>
      <article class="card stack">
        <strong>{{ l('亲子关系研究', 'Parent–child research') }}</strong>
        <span class="muted">{{
          l(
            '仅限知情授权的样本。比较双人位点或检查三人遗传一致性，无法判定亲子关系。',
            'Consenting participants only. Compare a pair or check inheritance in a trio. Cannot determine parentage.',
          )
        }}</span>
        <router-link to="/kinship">{{ l('进入亲缘研究', 'Open relatedness study') }} →</router-link>
      </article>
    </div>
  </section>
</template>
<style scoped>
.research {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 340px), 1fr));
  gap: 18px;
  margin-top: 18px;
}
article {
  padding: 20px;
}
</style>
