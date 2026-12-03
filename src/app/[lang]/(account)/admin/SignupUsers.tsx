'use client';

import { useState } from 'react';
import { next, type TimeUnit } from '@/lib/timeStats';
import { periodLabel } from './chartParts';
import { SignupCharts } from './SignupCharts';
import { UserList } from './UserList';

// The sign-up chart and user list share the clicked bar: picking one lists who signed up then.
export function SignupUsers({
  users,
  ...chart
}: { users: Parameters<typeof UserList>[0]['initialUsers'] } & Omit<Parameters<typeof SignupCharts>[0], 'selected' | 'onSelect'>) {
  const [selected, setSelected] = useState<{ start: string; unit: TimeUnit } | null>(null);
  const filter = selected
    ? {
        from: Date.parse(selected.start),
        to: next(selected.unit, new Date(selected.start)).getTime(),
        label: selected.unit === 'month' ? `in ${periodLabel(selected.unit, selected.start)}` : `${selected.unit === 'day' ? 'on' : 'in the'} ${periodLabel(selected.unit, selected.start)}`,
      }
    : null;
  return (
    <>
      <SignupCharts {...chart} selected={selected} onSelect={setSelected} />
      <UserList initialUsers={users} filter={filter} onClearFilter={() => setSelected(null)} />
    </>
  );
}
