import { useEffect, useState } from 'react';

const STORAGE_KEY = 'mymessages:selected-account';

export function getStoredAccount(): string | undefined {
  if (typeof window === 'undefined') return undefined;
  const params = new URLSearchParams(window.location.search);
  const urlAcct = params.get('account');
  if (urlAcct !== null) return urlAcct || undefined;
  try {
    return window.localStorage.getItem(STORAGE_KEY) || undefined;
  } catch {
    return undefined;
  }
}

export function useAccountScope(externalValue?: string) {
  const [account, setAccountState] = useState<string | undefined>(() =>
    externalValue !== undefined ? externalValue || undefined : getStoredAccount(),
  );

  useEffect(() => {
    if (externalValue !== undefined) {
      setAccountState(externalValue || undefined);
    }
  }, [externalValue]);

  const setAccount = (next: string | undefined) => {
    const clean = next?.trim() || undefined;
    setAccountState(clean);
    try {
      if (clean) {
        window.localStorage.setItem(STORAGE_KEY, clean);
      } else {
        window.localStorage.removeItem(STORAGE_KEY);
      }
    } catch {
      // ignore storage errors
    }
  };

  return { account, setAccount };
}
