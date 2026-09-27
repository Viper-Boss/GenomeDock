// SPDX-License-Identifier: AGPL-3.0-only
// Sponsor page settings. The Alipay / WeChat QR codes are image files in
// src/assets/sponsor/ (alipay.png, wechat.png); see the README there.

/** Link for sponsors outside China (GitHub Sponsors, PayPal, …). Empty = hidden. */
export const SPONSOR_INTL_URL = ''

/**
 * Blockchain addresses. An empty `address` shows the network as "coming
 * soon"; a filled one shows the address, a copy button and a QR code.
 */
export const SPONSOR_CRYPTO: { symbol: string; network: string; address: string; color: string }[] = [
  { symbol: 'USDT', network: 'TRC20', address: '', color: '#26a17b' },
  { symbol: 'ETH', network: 'ERC20', address: '', color: '#8a92b2' },
  { symbol: 'BTC', network: 'Bitcoin', address: '', color: '#f7931a' },
]
