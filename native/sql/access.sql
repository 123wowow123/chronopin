SELECT
  EXISTS(SELECT FROM "AdFreeSubscription" WHERE "userId"=$1 AND (status IN ('active','trialing','past_due') OR (status='canceled' AND "currentPeriodEnd">now())))
  OR EXISTS(SELECT FROM "PrepaidPlan" WHERE "userId"=$1 AND plan IN ('adfree','bundle') AND "utcEndDateTime">now())
  OR EXISTS(SELECT FROM "HeavyUserPlan" WHERE "userId"=$1 AND ((plan='subscription' AND status IN ('active','trialing','past_due')) OR "currentPeriodEnd">now())),
  EXISTS(SELECT FROM "PremiumSubscription" WHERE "userId"=$1 AND (status IN ('active','trialing','past_due') OR (status='canceled' AND "currentPeriodEnd">now())))
  OR EXISTS(SELECT FROM "PrepaidPlan" WHERE "userId"=$1 AND plan IN ('premium','bundle') AND "utcEndDateTime">now())
