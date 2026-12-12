import { createContext, useContext, useMemo, type ReactNode } from 'react';
import { en, queryExamples, type MessageKey } from './en';

export type Language = 'en';

const dictionaries: Record<Language, Record<MessageKey, string>> = { en };

export interface I18nValue {
  language: Language;
  /** Translate a catalog key, interpolating `{placeholders}`. */
  t: (key: MessageKey, vars?: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nValue>({
  language: 'en',
  t: (key, vars) => interpolate(en[key] ?? key, vars),
});

function interpolate(text: string, vars?: Record<string, string | number>): string {
  if (!vars) return text;
  return Object.entries(vars).reduce(
    (acc, [name, value]) => acc.replaceAll(`{${name}}`, String(value)),
    text,
  );
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const value = useMemo<I18nValue>(
    () => ({
      language: 'en',
      t: (key, vars) => interpolate(dictionaries.en[key] ?? key, vars),
    }),
    [],
  );
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

/** Translate outside React (class components, api modules). */
export function translate(key: MessageKey, vars?: Record<string, string | number>): string {
  return interpolate(en[key] ?? key, vars);
}

export function useI18n(): I18nValue {
  return useContext(I18nContext);
}

export { en, queryExamples };
export type { MessageKey };
