#let meta = (
  title: "Two Spark Tuning Cases",
  lang: "en",
  year: 2022
)

= Two Spark Tuning Cases

== Case A: Manual Skew Joins for Toutiao-gaming distirbution

To analyze "How Toutiao and Douyin contents mention games", we have to join toutiao & douyin impressions with game dim, and aggregate them:

```sql
WITH gaming_contents AS (
    SELECT device_id, content_id, SUM(metrics) FROM
        -- 100 billion, terabytes
        impression
    INNER JOIN
        -- billion rows
        dim_gaming_content
    USING (content_id)
    GROUP BY ALL
),
gaming_distribution_metrics AS (
    SELECT device_id, content_id, SUM(metrics)
    -- 1 billion
    FROM game_distribution_logs
    GROUP BY ALL
)
SELECT * FROM gaming_contents FULL JOIN game_distribution_logs
USING (device_id, content_id)
```

=== Aggregate before or after join

Compare below two sql pieces:

Aggregate after join:

```sql
SELECT device_id, content_id, SUM(metrics)
FROM
    impression
INNER JOIN
    dim_gaming_content
USING (content_id)
GROUP BY ALL
```

Pre-aggregate:

```sql
SELECT *
FROM
(
    SELECT device_id, content_id, SUM(metrics)
    FROM impression
    GROUP BY ALL
)
INNER JOIN
    dim_gaming_content
USING (content_id)
```

The two equivalent approach both contains an aggregation and a join, with same keys. The second way is more intuitive, and it follows the "best practise" to aggregate before joins, since it can reduce row counts for next stage.

However this reduction is decided by dataset cardinality. Specifically, this reduces row count by roughly `unique view/page view`, which unluckily only about 0.9, since most user does not watch a douyin video twice.

Assume cardinality of impression is 0.9, and the dim joining picks 10% of the impression. row count of each stage will be:

#table(
  table.header(
    [], [Input], [Intermediate], [Output]
  ),
  [Agg then Join],
  [Join then Agg],
  [1],
  [0.9],
  [0.09],
  [1],
  [0.1,0.09],
)

=== Manually handle the skewed join

The `dim_gaming_content` table is more than 1 billion rows, 10 GiB, making it hard to be broadcasted. But shuffling by `content_id` will cause serious data skew, because the daily hottest video on douyin, can be viewed by more than 100 million devices. If single video is still handleable by single reducer, few of them shuffled to a single reducer will be too large to compute.

The one and only way to save us from skew is *Broadcast*, since it is the only way to prevent shuffling. In this case, the skewed rows are _contents that are viewed by many devices_:

```sql
SELECT content_id
FROM impression
GROUP BY ALL
HAVING COUNT(1) > threshold
```

This turns the sql into:

```sql
WITH large_impression_content AS (
    SELECT content_id
    FROM impression
    GROUP BY ALL
    HAVING COUNT(1) > threshold
),
gaming_contents AS (
    (
        SELECT device_id, content_id, SUM(metrics)
        FROM
            impression
        INNER JOIN -- a broadcast hash join, since large_impression_content is very small
            large_impression_content
        USING (content_id)
        INNER JOIN
            dim_gaming_content
        USING (content_id)
        GROUP BY ALL
    )
    UNION ALL
    (
        SELECT device_id, content_id, SUM(metrics)
        FROM
            impression
        LEFT ANTI JOIN -- a non-skewed shuffled hash join, larges key has threshold-1 counts
            large_impression_content
        USING (content_id)
        INNER JOIN
            dim_gaming_content
        USING (content_id)
        GROUP BY ALL
    )
)
```

=== How Auto Optimization May Handle this

==== Bloom filter-based Runtime Filter

Here the inner join we focus on is acutally more like a predicate filter. What if we can do this filter *before* shuffling? Our dim table is not that large, but large enough to be not broadcastable.

Runtime filter help with this by turning this 10+ GiB predicate into a much smaller, boardcastable *Bloomfilter*. It is not accurate, but good enough to reduce size of the impression table a lot, though it does not help with skewing.

==== Semi Join Pushdown

Semi join is usually forgotten by some engineers. Here if all we want is to filter the impression table by dim table, but does not need any column other than join key from dim, and there's no duplicate rows (a lot of constraints, but very pratical in a well-designed DW), the inner join is actually a semi join, or existance join.

Given semi join / anti join's semantic is very simpler than inner join, Spark Catalyst does have rule `PushDownLeftSemiAntiJoin` since 3.0 to pushdown them through join, window, union, or aggregate, which exactly match our case here.

Limitations are 1. it only tries to do this when it is a broadcast join when push through an aggregate, since using shuffle join before aggregate may introduce more compute (not in our case, but we did analyzed this). 2. Not all inner joins are equivalent with a semi join, especially when agg have different key with inner join.

Consider below reordered sql:

```sql
-- inner join after agg
-- if the max_content_id a device watches is not in the dim,
-- it will just disappear, no matter how many other content it watches.
SELECT *
FROM (
    SELECT device_id, MAX(content_id) AS content_id, SUM(metric)
    FROM impression
    GROUP BY device_id
) impr
INNER JOIN dim
USING (content_id)

-- inner join before agg
-- device with above case is kept in result.
SELECT device_id, MAX(content_id), SUM(metric)
FROM (
    SELECT device_id, content_id, metric, dim.category
    FROM impression
    INNER JOIN dim
    USING (content_id)
) GROUP BY ALL
```

==== Auto Skew Join

Spark also have auto skew join optimization, based on map-stage output statistics. However the rules sometimes can fail when certain condition does not meet. Also it does salting-by-block rather than by row, and may not work when there's multi row or not aggragated.

Using this manual selective broadcast does cost some more compute, but is more stable, and these compute are scalable, not skew.

==== Exchange Reuse

Another point worth noticing is whether the broadcasted `large_impression_content` can be reused. Spark does have various exchange reuse and CTE optimization, but still these are not garuanteed. I used manual cache in pyspark at the time, but MATERIALIZED CTE introduced in spark 4.5 may help with it.

== Case B: An exploded retention curve

We are trying to analyze user's retention behavior by putting _all users with same age_ together. This require us to explode each user into a 2500 days curve for latter operation, and aggregate by `channel` which is fixed for a `device_id`.

```sql
SELECT channel, age, UDAF(metrics)
FROM (
    SELECT channel, device_id, metrics, age
    FROM source
    LATERAL VIEW POSEXPLODE(SEQUENCE(2500)) t AS age, metrics
)
GROUP BY channel, age
```

=== Use smaller shuffle + constraint instead of large shuffle

In this case, the row explodes by 2500x times, stream through biz logic, and aggregate. Rather than shuffling these 2500x rows, we prefer shuffling a 1x row counts:

```sql
SELECT channel, age, UDAF(metrics)
FROM (
    SELECT channel, device_id, metric, age
    FROM (
        SELECT * FROM source
        DISTRIBUTE BY channel
    )
    LATERAL VIEW POSEXPLODE(curve) t AS age, metric
)
GROUP BY channel, age
```

Here since all `age` values are exploded from same row and no shuffle happends between, *If the data is already hash-keyed by channel before explode, it must also already keyed by channel + age after explode*. Effectively this actually eliminate the second shuffle at all.

=== Use salting to handle data skew

In this biz senario we meet data skew again. a large `channel` may contains millions of `device_id`s, 2500x time will be even harder to compute on single node. Unlike above, this time we use *salting* to do it, since the following aggregation by `channel, age` is *partial aggregate*-able.

```sql
SELECT channel, age, UDAF(metrics)
FROM (
    SELECT channel, device_id, metric, age
    FROM (
        SELECT * FROM source
        DISTRIBUTE BY channel, INT(RAND() * 100) -- salt
    )
    LATERAL VIEW POSEXPLODE(curve) t AS age, metric
)
GROUP BY channel, age
```

By doing this we actually bring the second shuffle back. However this time the shuffle size each reducer receives will be much smaller, since many aggregation has been done on map side.

Also, this time _the mapper count each reducer should read from_ is much smaller, since the data is already partially colocated. This is a minor overhead improvement.
