const paths = {
  area: 'M3 7V3h4M13 3h4v4M17 13v4h-4M7 17H3v-4',
  window: 'M3 4h14v12H3zM3 7.500h14',
  full: 'M2.500 4h15v10h-15zM7 17h6',
  free: 'M5 14C1 9 5 3 11 3.500s8 6 4 9-5-.500-7 1-2 1.500-3 .500z',
  timer: 'M17 10a7 7 0 1 1-14 0a7 7 0 0 1 14 0zM10 6v4.500l3 1.500',
  text: 'M4 5.500v-2h12v2M10 3.500v13M8 16.500h4',
  color: 'M11 5l4 4M12.500 3.500a2 2 0 0 1 4 4L8 16l-4 .500.500-4z',
  pin: 'M6.500 3h7l-1 5.500 2.500 3H5l2.500-3zM10 11.500V17',
  trash: 'M3.500 5.500h13M8 5.500V3.500h4v2M5 5.500l.800 11h8.400l.800-11',
  pencil: 'M3.500 16.500l.800-3.800L13.500 3.500l3 3-9.200 9.200z',
  set: 'M2.500 6h8M15 6h2.500M2.500 14h3M10 14h7.500M15 6a2.200 2.200 0 1 1-4.400 0a2.200 2.200 0 0 1 4.400 0zM9.900 14a2.200 2.200 0 1 1-4.400 0a2.200 2.200 0 0 1 4.400 0z',
  cursor: 'M5 3l11 7-5 1.200L8 16z',
  crop: 'M6 2.500V14h11.500M2.500 6H14v11.500',
  arrow: 'M4 16L16 4M8.500 4H16v7.500',
  box: 'M3.500 5h13v10h-13z',
  pen: 'M3 14c3-9 5-9 6-4s3 5 8-5',
  mark: 'M4 17h12M6 12l7-9 3 3-7 8H6z',
  hide: 'M3.500 3.500h13v13h-13zM3.500 10h13M10 3.500v13',
  step: 'M17 10a7 7 0 1 1-14 0a7 7 0 0 1 14 0zM8.500 8l2-1.500V14',
  note: 'M3.500 4h13v9.500h-6.500L6.500 17v-3.500h-3z',
  undo: 'M7 5L3 9l4 4M3 9h9a4 4 0 0 1 0 8H9',
  x: 'M5 5l10 10M15 5L5 15',
  photo: 'M3 6.500h3l1.200-2h5.600l1.200 2h3v9.500H3zM12.800 11a2.800 2.800 0 1 1-5.600 0a2.800 2.800 0 0 1 5.600 0z',
  plus: 'M10 4v12M4 10h12',
  redo: 'M13 5l4 4-4 4M17 9H8a4 4 0 0 0 0 8h3',
  clip: 'M7 4H5v13h10V4h-2M7.5 2.5h5v3h-5z',
  repeat: 'M4 10a6 6 0 0 1 10.500-4L16 7.500M16 3.500v4h-4M16 10a6 6 0 0 1-10.500 4L4 12.500M4 16.500v-4h4',
  keys: 'M2.500 5.500h15v9h-15zM5.500 8.500h.01M8.500 8.500h.01M11.500 8.500h.01M14.500 8.500h.01M6.500 11.500h7',
  shield: 'M10 2.500l6 2v5c0 4-2.500 6.500-6 8-3.500-1.500-6-4-6-8v-5z',
  record: 'M2.500 5.500h10v9h-10zM12.500 9l5-2.500v7l-5-2.500',
  home: 'M3 3.500h5.500V9H3zM11.500 3.500H17V9h-5.500zM3 12h5.500v5H3zM11.500 12H17v5h-5.500z',
  guide: 'M5 2.500h10v15H5zM7.500 6.500h5M7.500 10h5M7.500 13.500h3',
  mic: 'M10 2.500a2.500 2.500 0 0 1 2.500 2.500v4.500a2.500 2.500 0 0 1-5 0V5A2.500 2.500 0 0 1 10 2.500zM4.500 9.500a5.500 5.500 0 0 0 11 0M10 15v2.500',
  sound: 'M3 8v4h3l4 3.500v-11L6 8zM13 7.500a3.500 3.500 0 0 1 0 5M15.500 5a7 7 0 0 1 0 10',
  play: 'M6 3.500l10 6.500-10 6.500z',
  pause: 'M7 4v12M13 4v12',
  stop: 'M5.500 5.500h9v9h-9z',
  back: 'M12.500 4L6.500 10l6 6',
  next: 'M7.500 4l6 6-6 6',
  down: 'M5.500 8l4.500 4.500L14.500 8',
  copy: 'M7 7h9.500v9.500H7zM4.500 13h-1V3.500H13v1',
  check: 'M4 10.500l4 4 8-9',
  grip: 'M7.500 5h.01M12.500 5h.01M7.500 10h.01M12.500 10h.01M7.500 15h.01M12.500 15h.01',
  save: 'M10 3v9.500M6 9l4 4 4-4M3.500 16.500h13',
  cut: 'M5 3v14M15 3v14M5 6h10M5 14h10',
  float: 'M16.500 10a6.500 6.500 0 1 1-13 0a6.500 6.500 0 0 1 13 0zM10 7.500v5M7.500 10h5',
}
export type IconName = keyof typeof paths

export function Icon({ name, fill, size = 18 }: { name: IconName; fill?: boolean; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" fill={fill ? 'currentColor' : 'none'} stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={paths[name]} />
    </svg>
  )
}
