-- A like on a pin is now a reaction, the same six a comment takes (0075):
-- love, haha, wow, sad, angry or like. One per person per pin, and "likeCount"
-- still counts them all. Every like given before this was a heart, so it
-- becomes 'love'. The per-pin counts are read off "Like" (IX_Like_pinId),
-- not the view, so PinBaseView and its cache stay as they are.
ALTER TABLE "Like" ADD COLUMN "reaction" varchar(10) NOT NULL DEFAULT 'love'
  CONSTRAINT "CK_Like_reaction" CHECK ("reaction" IN ('like', 'love', 'haha', 'wow', 'sad', 'angry'));
