INSERT INTO "HeavyUserPlan" ("userId", "plan", "stripeCustomerId", "stripeSubscriptionId", "status", "currentPeriodEnd", "cancelAtPeriodEnd")
       VALUES ($1, 'subscription', $2, $3, $4, $5, $6)
       ON CONFLICT ("userId") DO UPDATE SET
         "plan" = 'subscription',
         "stripeCustomerId" = EXCLUDED."stripeCustomerId",
         "stripeSubscriptionId" = EXCLUDED."stripeSubscriptionId",
         "status" = EXCLUDED."status",
         -- keep any one-off time already paid for past the subscription's own end
         "currentPeriodEnd" = GREATEST(EXCLUDED."currentPeriodEnd", "HeavyUserPlan"."currentPeriodEnd"),
         "cancelAtPeriodEnd" = EXCLUDED."cancelAtPeriodEnd",
         "utcUpdatedDateTime" = now()
