<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { BookUser, LockKeyhole } from 'lucide-vue-next'
import { api, errorText } from '../api/client'
import type { FileRecord, ReferenceRecord } from '../api/types'
import VariantDesk from '../components/VariantDesk.vue'
const { t, locale } = useI18n(),
  l = (a: string, b: string) => (locale.value === 'en' ? b : a)
type Profile = { id: string; alias: string; active: boolean }
const profiles = ref<Profile[]>([]),
  selected = ref(''),
  active = computed(() => profiles.value.find((x) => x.id === selected.value))
const files = ref<FileRecord[]>([]),
  refs = ref<ReferenceRecord[]>([])
const alias = ref(''),
  vcf = ref(''),
  rid = ref(''),
  consent = ref(false),
  busy = ref(false),
  error = ref(''),
  mode = ref('')
const gene =
  typeof history.state?.gene === 'string' && /^[A-Z0-9-]{1,32}$/.test(history.state.gene) ? history.state.gene : ''
const send = <T,>(data: object) => api.post<T>('/api/v1/profiles', data)
function reset(state = '') {
  mode.value = state
  vcf.value = rid.value = ''
  alias.value = state === 'rename' ? active.value?.alias || '' : ''
  consent.value = false
  error.value = ''
}
function createProfile() {
  select('')
  reset('create')
}
function select(id: string) {
  selected.value = id
  reset()
}
async function run(fn: () => Promise<void>) {
  if (busy.value) return
  error.value = ''
  busy.value = true
  try {
    await fn()
  } catch (e) {
    error.value = errorText(e, locale.value)
  } finally {
    busy.value = false
  }
}
async function refresh() {
  profiles.value = await send<Profile[]>({ action: 'list' })
}
onMounted(() =>
  run(async () => {
    await refresh()
    if (!profiles.value.length) reset('create')
    refs.value = (await api.get<ReferenceRecord[]>('/api/v1/references')).filter(
      (x) => x.validation_status === 'verified',
    )
    for (let page = 1; page <= 100; page++) {
      const list = await api.get<{ items: FileRecord[]; total: number }>(
        '/api/v1/files?page_size=200&page=' + page,
      )
      files.value.push(...list.items.filter((x) => x.exists && !x.gvcf && x.bgzf && x.format === 'vcf_gz'))
      if (!list.items.length || page * 200 >= list.total) break
    }
  }),
)
function submit() {
  return run(async () => {
    const action = mode.value,
      id = selected.value
    let next = id
    if (action === 'create') {
      next = (
        await send<{ id: string }>({
          action,
          alias: alias.value,
          vcf: vcf.value,
          reference_id: rid.value,
          consent: consent.value,
        })
      ).id
    } else if (action === 'rename') await send({ action, id, alias: alias.value })
    else if (action === 'delete') {
      await send({ action, id })
      next = ''
    } else if (action === 'consent') await send({ action, id, allow: !active.value?.active })
    else return
    select('')
    await refresh()
    select(next)
  })
}
</script>
<template>
  <div class="page stack profiles">
    <header class="page-head">
      <div>
        <h1>{{ l('个人变异档案', 'Sample profiles') }}</h1>
        <p>
          {{
            l(
              '用代号管理不同样本，在本地筛选变异、收藏基因和记录研究进展。',
              'Use aliases to explore variants, bookmark genes and keep separate local notes.',
            )
          }}
        </p>
      </div>
      <router-link class="btn" to="/personal?tab=locus">{{ t('nav.locus') }}</router-link>
      <button class="btn primary" :disabled="busy" @click="createProfile">
        ＋ {{ l('新建档案', 'New profile') }}
      </button>
    </header>
    <div v-if="gene" class="notice">
      {{ l('来自遗传特征页，请打开已授权档案搜索', 'Open an authorized profile to search for') }} {{ gene }} ·
      {{ l('仅查看记录，不预测表型', 'Record lookup only. No trait prediction.') }}
    </div>
    <div class="notice" role="alert" v-if="error">{{ error }}</div>
    <section class="card stack manager">
      <div class="row wrap">
        <BookUser :size="21" /><b>{{ l('本地档案', 'Local profiles') }} · {{ profiles.length }}</b>
        <select
          id="profile-choice"
          class="select"
          :disabled="busy"
          :value="selected"
          :aria-label="l('选择档案', 'Select profile')"
          @change="select(($event.target as HTMLSelectElement).value)"
        >
          <option value="">{{ l('选择档案', 'Select profile') }}</option>
          <option v-for="p in profiles" :value="p.id" :key="p.id">
            {{ p.alias }} {{ p.active ? '' : ' · ' + l('暂停', 'Paused') }}
          </option>
        </select>
        <span class="spacer" />
        <template v-if="active">
          <button class="btn sm" :disabled="busy" @click="reset('rename')">{{ l('改名', 'Rename') }}</button>
          <button class="btn sm" :disabled="busy" @click="reset('consent')">
            {{ active.active ? l('撤销授权', 'Revoke') : l('重新授权', 'Authorize') }}
          </button>
          <button class="btn sm" :disabled="busy" @click="reset('delete')">
            {{ l('删除档案', 'Delete profile') }}
          </button>
          <button class="btn sm" :disabled="busy" @click="select('')">
            <LockKeyhole :size="14" />{{ l('关闭档案', 'Close profile') }}
          </button>
        </template>
      </div>
      <small class="muted">{{
        l(
          '同一账户内分开管理，不提供账户间隔离。档案和笔记明文保存在本机或 NAS 数据库中，请勿写入实名。',
          'Profiles share one account. Local or NAS database entries are unencrypted. Avoid real names.',
        )
      }}</small>
      <form v-if="mode" class="stack" @submit.prevent="submit">
        <div class="row wrap">
          <label v-if="mode === 'create' || mode === 'rename'"
            >{{ l('代号', 'Alias') }}
            <input
              id="profile-alias"
              v-model.trim="alias"
              required
              maxlength="40"
              class="input"
              autocomplete="off"
          /></label>
          <template v-if="mode === 'create'">
            <label
              >{{ l('单样本 VCF', 'One-sample VCF') }}
              <select required class="select" v-model="vcf" id="profile-vcf">
                <option value="">{{ l('请选择', 'Select') }}</option>
                <option v-for="f in files" :key="f.id" :value="f.id">{{ f.display_name }}</option>
              </select></label
            >
            <label
              >{{ l('参考基因组', 'Reference') }}
              <select required class="select" v-model="rid" id="profile-ref">
                <option value="">{{ l('请选择', 'Select') }}</option>
                <option v-for="r in refs" :key="r.id" :value="r.id">{{ r.name }}</option>
              </select></label
            >
          </template>
        </div>
        <div v-if="mode === 'create'" class="muted small">
          {{
            l(
              '每份档案绑定一份已建索引的 BGZF VCF，须含 GT 及序列长度、MD5。多样本文件请先按样本拆分。',
              'Bind one indexed BGZF VCF per profile. GT, contig lengths and MD5 required. Split multi-sample files first.',
            )
          }}
          <router-link to="/files">{{ l('登记文件', 'Register') }}</router-link> ·
          <router-link to="/references">{{ l('参考库', 'References') }}</router-link>
        </div>
        <label v-if="mode === 'create' || (mode === 'consent' && !active?.active)"
          ><input type="checkbox" required id="profile-consent" v-model="consent" />
          {{
            l(
              '这是我的数据或我已获明确授权，涉及未成年人已获合法监护人许可并保护其权益。',
              'My data or explicitly authorized. For minors I have legal guardian authorization and protect their interests.',
            )
          }}</label
        >
        <div class="notice" v-if="mode === 'consent' && active?.active">
          {{
            l(
              '暂停查看与编辑，保留本地笔记。请同步关闭其他已打开的页面。',
              'Suspend profile access and keep local notes. Close any other open sessions.',
            )
          }}
        </div>
        <div class="notice" v-if="mode === 'delete'">
          {{
            l(
              '将永久删除此档案和全部收藏、笔记。原始文件保留。',
              'Permanently remove this profile and all its notes and bookmarks. Source files are retained.',
            )
          }}
        </div>
        <div class="row">
          <button class="btn primary" id="profile-submit" :disabled="busy">
            {{
              busy
                ? l('处理中…', 'Working…')
                : mode === 'create'
                  ? l('核验并打开', 'Verify & open')
                  : l('确认', 'Confirm')
            }}</button
          ><button type="button" class="btn" :disabled="busy" @click="reset()">{{ l('取消', 'Cancel') }}</button>
        </div>
      </form>
    </section>
    <VariantDesk
      v-if="active?.active && !mode"
      :key="active.id"
      :id="active.id"
      :gene="gene"
      :alias="active.alias"
    />
    <div v-else-if="!mode" class="notice">
      {{
        active
          ? l('已撤销此档案的访问授权。', 'Access to this profile is suspended.')
          : l('选择或创建一份档案开始浏览。', 'Select or create a profile to begin.')
      }}
    </div>
  </div>
</template>
<style scoped>
.manager {
  padding: 18px;
}
.manager :is(input, select, label) {
  max-width: 100%;
  min-width: 0;
}
.manager form {
  border-top: 1px solid var(--border);
  padding-top: 16px;
}
.manager label {
  font-size: 14px;
  overflow-wrap: anywhere;
}
.manager label select {
  max-width: min(100%, 280px);
}
</style>
