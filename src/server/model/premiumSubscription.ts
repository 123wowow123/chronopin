import * as db from '../db';
import PrepaidPlan from './prepaidPlan';

// The $20 a month premium plan (0223): one row per user who has subscribed,
// kept in step with the Stripe subscription by the webhook. Same shape and
// rules as AdFreeSubscription.
export type PremiumStatus = {
  active: boolean;
  status: string | null;
  currentPeriodEnd: string | null;
  cancelAtPeriodEnd: boolean;
  hasCustomer: boolean;
};

const ACTIVE = new Set(['active', 'trialing', 'past_due']);
const CACHE_TTL_MS = 60_000;
const CACHE_MAX = 5_000;

function activeCache(): Map<number, { active: boolean; expires: number }> {
  const g = globalThis as unknown as { __chronopinPremiumCache?: Map<number, { active: boolean; expires: number }> };
  return (g.__chronopinPremiumCache ??= new Map());
}

export default class PremiumSubscription {
  static invalidate(userId: number): void {
    activeCache().delete(userId);
  }

  static async isActive(userId: number): Promise<boolean> {
    const cache = activeCache();
    const hit = cache.get(userId);
    if (hit && hit.expires > Date.now()) return hit.active;
    const active = (await PremiumSubscription.status(userId)).active;
    cache.delete(userId);
    cache.set(userId, { active, expires: Date.now() + CACHE_TTL_MS });
    if (cache.size > CACHE_MAX) cache.delete(cache.keys().next().value!);
    return active;
  }

  static async status(userId: number): Promise<PremiumStatus> {
    const [[row], prepaid] = await Promise.all([
      db.query<{ status: string; currentPeriodEnd: Date | null; cancelAtPeriodEnd: boolean }>(
        `SELECT "status", "currentPeriodEnd", "cancelAtPeriodEnd" FROM "PremiumSubscription" WHERE "userId" = $1`,
        [userId],
      ),
      // A month paid once with WeChat Pay (0235) keeps the plan on with no Stripe subscription behind it.
      PrepaidPlan.paidThrough(userId, ['premium', 'bundle']),
    ]);
    const end = row?.currentPeriodEnd ? new Date(row.currentPeriodEnd) : null;
    const paidThrough = end != null && end.getTime() > Date.now();
    const subscribed = !!row && (ACTIVE.has(row.status) || (row.status === 'canceled' && paidThrough));
    if (prepaid && !subscribed) return { active: true, status: 'prepaid', currentPeriodEnd: prepaid.toISOString(), cancelAtPeriodEnd: true, hasCustomer: !!row };
    if (!row) return { active: false, status: null, currentPeriodEnd: null, cancelAtPeriodEnd: false, hasCustomer: false };
    return {
      active: subscribed,
      status: row.status,
      currentPeriodEnd: end ? end.toISOString() : null,
      cancelAtPeriodEnd: row.cancelAtPeriodEnd,
      hasCustomer: true,
    };
  }

  // Admins see premium content without paying.
  static async hasAccess(user: { id: number; role?: string }): Promise<boolean> {
    return user.role === 'admin' || (await PremiumSubscription.isActive(user.id));
  }

  static async customerId(userId: number): Promise<string | null> {
    const [row] = await db.query<{ stripeCustomerId: string }>(`SELECT "stripeCustomerId" FROM "PremiumSubscription" WHERE "userId" = $1`, [userId]);
    return row?.stripeCustomerId ?? null;
  }

  static async userIdForCustomer(customerId: string): Promise<number | null> {
    const [row] = await db.query<{ userId: number }>(`SELECT "userId" FROM "PremiumSubscription" WHERE "stripeCustomerId" = $1`, [customerId]);
    return row?.userId ?? null;
  }

  // Everyone whose plan is on right now, for the push of a new position.
  static async activeUserIds(): Promise<number[]> {
    const rows = await db.query<{ userId: number }>(
      `SELECT "userId" FROM "PremiumSubscription"
       WHERE "status" IN ('active', 'trialing', 'past_due') OR ("status" = 'canceled' AND "currentPeriodEnd" > now())
       UNION SELECT "userId" FROM "PrepaidPlan" WHERE "plan" IN ('premium', 'bundle') AND "utcEndDateTime" > now()`,
    );
    return rows.map((r) => Number(r.userId));
  }

  static async save(
    userId: number,
    fields: { customerId: string; subscriptionId: string | null; status: string; currentPeriodEnd: Date | null; cancelAtPeriodEnd: boolean },
  ) {
    await db.query(
      `INSERT INTO "PremiumSubscription" ("userId", "stripeCustomerId", "stripeSubscriptionId", "status", "currentPeriodEnd", "cancelAtPeriodEnd")
       VALUES ($1, $2, $3, $4, $5, $6)
       ON CONFLICT ("userId") DO UPDATE SET
         "stripeCustomerId" = EXCLUDED."stripeCustomerId",
         "stripeSubscriptionId" = EXCLUDED."stripeSubscriptionId",
         "status" = EXCLUDED."status",
         "currentPeriodEnd" = EXCLUDED."currentPeriodEnd",
         "cancelAtPeriodEnd" = EXCLUDED."cancelAtPeriodEnd",
         "utcUpdatedDateTime" = now()`,
      [userId, fields.customerId, fields.subscriptionId, fields.status, fields.currentPeriodEnd, fields.cancelAtPeriodEnd],
    );
    PremiumSubscription.invalidate(userId);
  }
}
