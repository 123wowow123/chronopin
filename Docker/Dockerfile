# Chronopin: Next.js standalone server on Node.js 24 LTS.
#
#   docker build -f Docker/Dockerfile -t chronopin .
#   docker compose -f Docker/docker-compose.prod.yml up app
#
# No database is needed to build: pages that read data render per request.
#
# The base image comes from AWS ECR Public's mirror of Docker Hub's official
# node image: GitHub's shared runners are rate limited by Docker Hub (429).

# The workflow passes NODE_IMAGE: AWS ECR Public normally, Google's Docker Hub
# mirror when ECR Public answers 429 "Data limit exceeded" (2026-10-17).
ARG NODE_IMAGE=public.ecr.aws/docker/library/node:24-bookworm-slim

# Both the application and the event refresh tools use sandboxed Chromium.
FROM ${NODE_IMAGE} AS base
ENV NEXT_TELEMETRY_DISABLED=1 \
    CHROMIUM_PATH=/usr/bin/chromium
RUN apt-get update && apt-get install -y --no-install-recommends \
    chromium ca-certificates fonts-liberation bind9-dnsutils \
    poppler-utils tesseract-ocr tesseract-ocr-eng \
    && rm -rf /var/lib/apt/lists/*

FROM base AS dependencies
WORKDIR /code
COPY package.json package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci

FROM dependencies AS build
COPY --chown=node:node . .
# Compile the same browser and proxy code for the isolated image checks.
RUN node_modules/.bin/tsc --target es2022 --module commonjs --esModuleInterop \
    --skipLibCheck --strict --outDir .browser-check scripts/checkBrowser.ts \
    && printf '%s\n' '{"type":"commonjs"}' > .browser-check/package.json
RUN --mount=type=cache,target=/code/.next/cache npm run build

FROM build AS tools
RUN chown node:node /code
USER node

FROM base AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    PORT=9000 \
    HOSTNAME=0.0.0.0

# The standalone output is the server plus only the node_modules it uses.
# Owned by the user the server runs as: it rewrites its prerendered pages
# under .next/server and fills .next/cache as they revalidate, and as root's
# they failed with EACCES and were rebuilt on every request instead.
COPY --from=build --chown=node:node /code/.next/standalone ./
COPY --from=build --chown=node:node /code/.next/static ./.next/static
COPY --from=build /code/public ./public
# The OKF docs: the daily pin jobs read their strategy from them at run time
# (src/server/jobs/prompt.ts).
COPY --from=build /code/docs/okf ./docs/okf

COPY --from=build /code/.browser-check ./.browser-check

USER node
EXPOSE 9000
CMD ["node", "server.js"]
