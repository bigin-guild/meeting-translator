import { clsx, type ClassValue } from 'clsx'
import { extendTailwindMerge } from 'tailwind-merge'

// The type scale's text-* sizes (globals.css @theme) must be known here, or they merge as colours and get dropped.
const twMerge = extendTailwindMerge({
  extend: {
    theme: {
      text: ['title', 'heading', 'body', 'label', 'meta', 'caption', 'caption-sm'],
      radius: ['card', 'tile', 'popover', 'item'],
    },
  },
})

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}
