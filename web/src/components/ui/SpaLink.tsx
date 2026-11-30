import type { AnchorHTMLAttributes, MouseEvent } from 'react';

type NavigateFn = (href: string) => void;
let registeredNavigate: NavigateFn | null = null;

export function registerSpaNavigate(fn: NavigateFn | null) {
  registeredNavigate = fn;
}

export function navigateSpa(href: string) {
  if (registeredNavigate) {
    registeredNavigate(href);
  } else if (typeof window !== 'undefined') {
    window.location.href = href;
  }
}

export interface SpaLinkProps extends AnchorHTMLAttributes<HTMLAnchorElement> {
  href: string;
}

export function SpaLink({ href, onClick, ...rest }: SpaLinkProps) {
  const handleClick = (e: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(e);
    if (
      e.defaultPrevented ||
      e.metaKey ||
      e.ctrlKey ||
      e.shiftKey ||
      e.altKey ||
      rest.target === '_blank'
    ) {
      return;
    }
    if (registeredNavigate) {
      e.preventDefault();
      registeredNavigate(href);
    }
  };

  return <a href={href} onClick={handleClick} {...rest} />;
}
