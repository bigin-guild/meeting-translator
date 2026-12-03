import type { SVGProps } from 'react'
import { ICONS, type IconName, type IconPaths } from '@/icons/generated'

export type { IconName }

export interface IconProps extends Omit<SVGProps<SVGSVGElement>, 'name'> {
  name: IconName
  /** Solid when active, selected or on; stroke at rest. */
  active?: boolean
  /** Accessible label; without it the icon is decorative. */
  label?: string
}

/** HugeIcons Pro icon. Size via className (size-4); colour follows currentColor. */
export function Icon({ name, active = false, label, ...props }: IconProps) {
  const paths: IconPaths = ICONS[name][active ? 'solid' : 'stroke']
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 24 24"
      width={24}
      height={24}
      fill="currentColor"
      data-slot="icon"
      aria-hidden={label ? undefined : true}
      aria-label={label}
      role={label ? 'img' : undefined}
      focusable="false"
      {...props}
    >
      {paths.map((p, i) => (
        <path key={i} d={p[0]} fillRule={p.length === 2 ? 'evenodd' : 'nonzero'} />
      ))}
    </svg>
  )
}
