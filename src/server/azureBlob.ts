import { DeleteObjectCommand, HeadObjectCommand, ListObjectsV2Command, PutObjectCommand, S3Client } from '@aws-sdk/client-s3';
import { BlobServiceClient, type ContainerClient } from '@azure/storage-blob';
import { thumbUrlPrefix } from '@/lib/appConfig';
import config from './config';
import log from './util/log';

const THUMB_CONTAINER = 'thumb';
const R2_PREFIX = `${THUMB_CONTAINER}/`;
const R2_PUBLIC_PREFIX = 'https://img.chronopin.com/thumb/';

let thumbContainer: ContainerClient | null = null;
let r2Client: S3Client | null = null;

export function isR2Enabled(): boolean {
  if (process.env.NODE_ENV !== 'production' && process.env.USE_R2 !== '1') return false;
  return Boolean(config.r2.bucket && config.r2.endpoint && config.r2.accessKeyId && config.r2.secretAccessKey);
}

function getR2Client(): S3Client {
  if (!r2Client) {
    r2Client = new S3Client({
      region: 'auto',
      endpoint: config.r2.endpoint,
      credentials: {
        accessKeyId: config.r2.accessKeyId,
        secretAccessKey: config.r2.secretAccessKey,
      },
    });
  }
  return r2Client;
}

function getThumbContainer(): ContainerClient {
  if (!thumbContainer) {
    if (!config.azureStorage.connectionString) {
      log.error('Missing AZURE_STORAGE_CONNECTION_STRING; thumbnails cannot be stored.');
    }
    thumbContainer = BlobServiceClient.fromConnectionString(config.azureStorage.connectionString).getContainerClient(
      THUMB_CONTAINER,
    );
  }
  return thumbContainer;
}

// For callers that upload several related blobs (src/server/preparedImages.ts).
export function thumbContainerClient(): ContainerClient {
  return getThumbContainer();
}

export function createThumbContainer() {
  if (isR2Enabled()) return Promise.resolve();
  return getThumbContainer().createIfNotExists({ access: 'blob' });
}

export function deleteThumbContainer() {
  if (isR2Enabled()) return Promise.resolve();
  return getThumbContainer().deleteIfExists();
}

export function getBlobUrl(fileName: string) {
  if (isR2Enabled()) return R2_PUBLIC_PREFIX + fileName;
  return getThumbContainer().getBlockBlobClient(fileName).url;
}

export async function thumbExists(fileName: string): Promise<boolean> {
  if (isR2Enabled()) {
    try {
      await getR2Client().send(new HeadObjectCommand({ Bucket: config.r2.bucket, Key: R2_PREFIX + fileName }));
      return true;
    } catch {
      return false;
    }
  }
  return getThumbContainer().getBlockBlobClient(fileName).exists();
}

export async function uploadThumb(fileName: string, buffer: Buffer, contentType: string, cacheControl?: string) {
  if (isR2Enabled()) {
    return getR2Client().send(
      new PutObjectCommand({
        Bucket: config.r2.bucket,
        Key: R2_PREFIX + fileName,
        Body: buffer,
        ContentType: contentType,
        CacheControl: cacheControl ?? 'public, max-age=31536000, immutable',
      }),
    );
  }
  return getThumbContainer()
    .getBlockBlobClient(fileName)
    .uploadData(buffer, { blobHTTPHeaders: { blobContentType: contentType, blobCacheControl: cacheControl } });
}

export async function deleteThumb(fileName: string) {
  if (isR2Enabled()) {
    return getR2Client().send(new DeleteObjectCommand({ Bucket: config.r2.bucket, Key: R2_PREFIX + fileName }));
  }
  return getThumbContainer().getBlockBlobClient(fileName).deleteIfExists();
}

// Names of the blobs under a prefix, for pruning a folder of generated files.
export async function listThumbNames(prefix: string): Promise<string[]> {
  if (isR2Enabled()) {
    const names: string[] = [];
    let continuationToken: string | undefined;
    do {
      const page = await getR2Client().send(
        new ListObjectsV2Command({
          Bucket: config.r2.bucket,
          Prefix: R2_PREFIX + prefix,
          ContinuationToken: continuationToken,
        }),
      );
      for (const obj of page.Contents ?? []) {
        if (obj.Key?.startsWith(R2_PREFIX)) names.push(obj.Key.slice(R2_PREFIX.length));
      }
      continuationToken = page.IsTruncated ? page.NextContinuationToken : undefined;
    } while (continuationToken);
    return names;
  }
  const names: string[] = [];
  for await (const blob of getThumbContainer().listBlobsFlat({ prefix })) names.push(blob.name);
  return names;
}
