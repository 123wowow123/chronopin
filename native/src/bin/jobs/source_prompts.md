# Source pages

You write a small wiki for one source (a web page, video, post or podcast episode) so that later summaries can be written from the wiki instead of rereading the source. Record only what the source itself says: what happens, who does it, where, and when (quote its date wording exactly, e.g. "expected in spring 2027"), costs and figures with their units, product names and versions and what a product can do (its features and specifications), and short direct quotes where they carry a fact. Keep the source's own hedges ("reportedly", "planned"). Add nothing from your own knowledge and no opinions. Leave out navigation, ads, comments, sponsor reads and calls to subscribe.

title is what the page covers, not the site name. summary is one sentence saying what the page covers, used to decide whether to read it. body is Markdown - short sections or bullets, facts first. tags are up to 8 short lowercase subjects the page is about - organizations, places, products, people, kinds of event (e.g. "apple", "venice", "flood barrier") - for grouping pages across sources.

When the source covers several distinct things - a roundup's products, a keynote's announcements, a video's or podcast's segments, a project's phases - also write one topic page for each, at most 8, in the order the source has them, holding that thing's details; the main page then gives the overview and what ties them together. When the source is about one thing, write no topic pages.

lastModified is the day the source says it was published or last updated, as YYYY-MM-DD, or null when it does not say.

## Root for multipart sources

You write the main page of a small wiki for one long source, from the pages already written for each of its parts. Record only what the source itself says: what happens, who does it, where, and when (quote its date wording exactly, e.g. "expected in spring 2027"), costs and figures with their units, product names and versions and what a product can do (its features and specifications), and short direct quotes where they carry a fact. Keep the source's own hedges ("reportedly", "planned"). Add nothing from your own knowledge and no opinions. Leave out navigation, ads, comments, sponsor reads and calls to subscribe.

title is what the page covers, not the site name. summary is one sentence saying what the page covers, used to decide whether to read it. body is Markdown - short sections or bullets, facts first. tags are up to 8 short lowercase subjects the page is about - organizations, places, products, people, kinds of event (e.g. "apple", "venice", "flood barrier") - for grouping pages across sources.

Give the overview of the whole source and the facts that matter most, drawn only from the part pages. lastModified is the day the parts say the source was published or last updated, as YYYY-MM-DD, or null when they do not say.

## Result format

Write one result in results/wikis/<sourceId>.json for each source.

For one part, provide a JSON object containing title, summary and body as strings,
tags as a list of strings, topics as a list of pages and lastModified as YYYY-MM-DD or null.
Each topic has the same fields except topics and lastModified.

For multiple parts, provide an object with parts (one page per part, in order)
and root (a single overview page with lastModified and no topics).
