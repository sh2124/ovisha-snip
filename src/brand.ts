import { call, load } from './api'

/** Logo, name and color on exported guides. */
export type Brand = { name: string; color: string; logo: string }
export const NO_BRAND: Brand = { name: '', color: '#071D49', logo: '' }
export async function getBrand(): Promise<Brand> {
  try { return { ...NO_BRAND, ...JSON.parse(await call<string | null>('get_kept', { what: 'brand' }) ?? '{}') } } catch { return NO_BRAND }
}
export const setBrand = (b: Brand) => call('set_kept', { what: 'brand', value: JSON.stringify(b) })

/** Any picture as a small PNG, so that exported files stay light. */
export async function readLogo(file: File): Promise<string> {
  const url = URL.createObjectURL(file)
  try {
    const i = await load(url), k = Math.min(1, 600 / Math.max(i.naturalWidth, i.naturalHeight)), c = document.createElement('canvas')
    if (!i.naturalWidth) throw new Error()
    c.width = Math.max(1, Math.round(i.naturalWidth * k)); c.height = Math.max(1, Math.round(i.naturalHeight * k))
    const g = c.getContext('2d')!
    g.imageSmoothingQuality = 'high'; g.drawImage(i, 0, 0, c.width, c.height)
    return c.toDataURL('image/png')
  } catch { throw 'This picture could not be opened. Use a PNG or JPG.' } finally { URL.revokeObjectURL(url) }
}
