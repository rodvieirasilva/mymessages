import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { en, I18nProvider, useI18n } from './index';

function Probe() {
  const { t, language } = useI18n();
  return (
    <span data-testid="probe">
      {language}|{t('header.search')}|{t('filters.date', { range: 'a → b' })}|
      {t('missing.key' as never)}
    </span>
  );
}

afterEach(cleanup);

describe('i18n', () => {
  it('translates, interpolates placeholders and falls back to the key', () => {
    render(
      <I18nProvider>
        <Probe />
      </I18nProvider>,
    );
    expect(screen.getByTestId('probe').textContent).toBe(
      'en|Search|Date: a → b|missing.key',
    );
  });

  it('works without a provider (default context) and the catalog has no empty values', () => {
    render(<Probe />);
    expect(screen.getByTestId('probe').textContent).toContain('|Search|');
    for (const [key, value] of Object.entries(en)) {
      expect(value.trim(), key).not.toBe('');
    }
  });
});
