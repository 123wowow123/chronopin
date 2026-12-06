import { json, route } from '@/server/http';
import { getStockOutlook } from '@/server/model/stockOutlook';

// The week's top bullish and bearish stock, as the news job last projected them.
// GET /api/trades/outlook
export const GET = route(async () => json({ picks: await getStockOutlook() }, 200, { 'Cache-Control': 'public, max-age=300' }));
