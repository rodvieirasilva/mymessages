import { useId } from 'react';

export interface BrandMarkProps {
  className?: string;
}

export function BrandMark({ className = 'h-7 w-7' }: BrandMarkProps) {
  const gradId = useId();
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 128 128"
      fill="none"
      aria-hidden="true"
      data-testid="brand-mark"
      className={className}
    >
      <defs>
        <linearGradient id={gradId} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor="#2563eb" />
          <stop offset="50%" stopColor="#3b82f6" />
          <stop offset="100%" stopColor="#4f46e5" />
        </linearGradient>
      </defs>
      <rect x="4" y="4" width="120" height="120" rx="30" fill={`url(#${gradId})`} />
      <rect
        x="6"
        y="6"
        width="116"
        height="116"
        rx="28"
        stroke="#ffffff"
        strokeOpacity="0.22"
        strokeWidth="2"
      />
      <path
        d="M36 28 H92 C99.7 28 106 34.3 106 42 V74 C106 81.7 99.7 88 92 88 H53 L32 102 C30.1 103.3 27.5 101.9 27.5 99.6 V85.8 C24.1 83.2 22 78.9 22 74 V42 C22 34.3 28.3 28 36 28 Z"
        fill="#ffffff"
      />
      <path
        d="M33 42 L64 63 L95 42"
        stroke={`url(#${gradId})`}
        strokeWidth="7"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <circle cx="87" cy="83" r="17" fill="#1d4ed8" stroke="#ffffff" strokeWidth="4" />
      <circle cx="85" cy="81" r="6" stroke="#ffffff" strokeWidth="3" />
      <path d="M89.5 85.5 L94.5 90.5" stroke="#ffffff" strokeWidth="3" strokeLinecap="round" />
    </svg>
  );
}
