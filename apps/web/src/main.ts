// SPDX-License-Identifier: AGPL-3.0-only
// GenomeDock web UI — Copyright (C) 2026 Viper-Boss and GenomeDock contributors
import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import { router } from './router'
import { i18n } from './i18n'
import './styles/base.css'

createApp(App).use(createPinia()).use(i18n).use(router).mount('#app')
