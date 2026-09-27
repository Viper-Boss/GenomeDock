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
  { symbol: 'USDT', network: 'TRC20 · Tron', address: 'TEwbANy1Mo3DFdT6CMphgjU511LzbCoQsm', color: '#26a17b' },
  { symbol: 'BTC', network: 'Bitcoin', address: 'bc1q8m5fp9jgmve8sjva2cfdwhs3pc65723nezrc3v', color: '#f7931a' },
  { symbol: 'ETH', network: 'Ethereum', address: '0x9d955292BD72904fB5D5D9A147250A625f80c6E5', color: '#8a92b2' },
  { symbol: 'SOL', network: 'Solana', address: '24BL4HqrJUdDzg6fu3yk4Qi5oh6utRUWEQitpCa5HgwS', color: '#9945ff' },
]
