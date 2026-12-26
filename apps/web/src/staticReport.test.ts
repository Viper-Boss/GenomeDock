// @vitest-environment jsdom
// SPDX-License-Identifier: AGPL-3.0-only
import { expect, test } from 'vitest'
import { staticReport } from './staticReport'

test('report export retains tables without active content or resources', () => {
  const result = staticReport('<style>@import "evil"</style><meta http-equiv=refresh content="0;url=evil"><table onclick="evil"><tr><td>42</td></tr></table><svg onload="evil"></svg><img src="evil"><script>evil()</script><a href="evil">click</a>')
  expect(result).toContain('<td>42</td>')
  expect(result).not.toMatch(/evil|onclick|src=|<script|<svg|<img|href=/)
  expect(result).toContain('default-src')
})
