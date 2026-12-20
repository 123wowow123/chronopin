import { I18nScope } from '@/components/I18nScope';

export default function ProfileScopeLayout({ children }: { children: React.ReactNode }) {
  return <I18nScope namespaces={['profile']}>{children}</I18nScope>;
}
