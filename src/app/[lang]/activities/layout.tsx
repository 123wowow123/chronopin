import { I18nScope } from '@/components/I18nScope';

export default function ActivitiesScopeLayout({ children }: { children: React.ReactNode }) {
  return <I18nScope namespaces={['guides']}>{children}</I18nScope>;
}
