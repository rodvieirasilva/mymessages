import type { ReactNode } from 'react';

export function Card({
  children,
  className = '',
  testId,
}: {
  children: ReactNode;
  className?: string;
  testId?: string;
}) {
  return (
    <div data-testid={testId} className={`ui-card ${className}`}>
      {children}
    </div>
  );
}

export function CardHeader({ title, right }: { title: ReactNode; right?: ReactNode }) {
  return (
    <div className="ui-card-header flex items-center justify-between gap-2">
      <span>{title}</span>
      {right}
    </div>
  );
}
