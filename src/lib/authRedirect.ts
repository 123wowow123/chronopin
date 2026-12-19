import { localizePath, splitLocale } from './i18n/config';

// Pages there is no point coming back to once signed in.
const AUTH_PATHS = ['/login', '/signup', '/logout'];

// Where logging in goes next: the ?redirect path if it is on this site and not
// an auth page, else home. Log in from the signup page used to land back on
// signup.
export function afterLoginPath(redirect: string | null | undefined): string {
  // '//host', '/\host', and control/whitespace characters like '/\t/host'
  // (which WHATWG URL parsing strips into '//host') all leave the site.
  if (
    !redirect ||
    !redirect.startsWith('/') ||
    redirect.startsWith('//') ||
    redirect.startsWith('/\\') ||
    /[\s\\\x00-\x1f\x7f]/.test(redirect)
  ) {
    return '/';
  }
  try {
    const parsed = new URL(redirect, 'https://chronopin.local');
    if (parsed.origin !== 'https://chronopin.local' || !parsed.pathname.startsWith('/') || parsed.pathname.startsWith('//')) {
      return '/';
    }
  } catch {
    return '/';
  }
  // "/es/login" is the login page too; home stays in the same language.
  const { locale, path } = splitLocale(redirect.split(/[?#]/)[0].toLowerCase());
  const isAuth = AUTH_PATHS.some((auth) => path === auth || path.startsWith(`${auth}/`));
  return isAuth ? (locale ? localizePath('/', locale) : '/') : redirect;
}

export type AuthPage = '/login' | '/signup';

// A Log in or Sign up link that comes back to this page afterwards.
export function authHref(page: AuthPage, pathname: string | null | undefined): string {
  const next = afterLoginPath(pathname);
  return next === '/' ? page : `${page}?redirect=${encodeURIComponent(next)}`;
}
