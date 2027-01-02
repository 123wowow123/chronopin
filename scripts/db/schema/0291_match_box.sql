-- Optional user mark, in ten-thousandths of the upright photo from the top left.
ALTER TABLE "RescueVeggiesMatch" ADD COLUMN box integer[],
    ADD CONSTRAINT match_box_bounds CHECK (box IS NULL OR (
        array_ndims(box) = 1 AND cardinality(box) = 4 AND array_lower(box,1) = 1
        AND array_position(box, NULL) IS NULL
        AND 0 <= box[1] AND box[1] < box[3] AND box[3] <= 10000
        AND 0 <= box[2] AND box[2] < box[4] AND box[4] <= 10000));
