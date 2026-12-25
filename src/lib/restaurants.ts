import { distanceKm, type Place } from './distance';

// City navigation runs west to east by city-center longitude.
export const RESTAURANT_REGIONS = [
  { slug: 'kauai', name: 'Kauai', country: 'United States', state: 'Hawaii', timeZone: 'Pacific/Honolulu', latitude: 22.0964, longitude: -159.5261 },
  { slug: 'honolulu', name: 'Honolulu', country: 'United States', state: 'Hawaii', timeZone: 'Pacific/Honolulu', latitude: 21.3099, longitude: -157.8581 },
  { slug: 'maui', name: 'Maui', country: 'United States', state: 'Hawaii', timeZone: 'Pacific/Honolulu', latitude: 20.7984, longitude: -156.3319 },
  { slug: 'kona', name: 'Kona', country: 'United States', state: 'Hawaii', timeZone: 'Pacific/Honolulu', latitude: 19.64, longitude: -155.9969 },
  { slug: 'anchorage', name: 'Anchorage', country: 'United States', state: 'Alaska', timeZone: 'America/Anchorage', latitude: 61.2181, longitude: -149.9003 },
  { slug: 'mendocino', name: 'Mendocino', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 39.3077, longitude: -123.7995 },
  { slug: 'victoria', name: 'Victoria', country: 'Canada', state: 'British Columbia', timeZone: 'America/Vancouver', latitude: 48.4284, longitude: -123.3656 },
  { slug: 'vancouver', name: 'Vancouver', country: 'Canada', state: 'British Columbia', timeZone: 'America/Vancouver', latitude: 49.2827, longitude: -123.1207 },
  { slug: 'whistler', name: 'Whistler', country: 'Canada', state: 'British Columbia', timeZone: 'America/Vancouver', latitude: 50.1163, longitude: -122.9574 },
  { slug: 'portland', name: 'Portland', country: 'United States', state: 'Oregon', timeZone: 'America/Los_Angeles', latitude: 45.5152, longitude: -122.6784 },
  { slug: 'sonoma', name: 'Sonoma', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 38.2919, longitude: -122.458 },
  { slug: 'san-francisco', name: 'San Francisco', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 37.7749, longitude: -122.4194 },
  { slug: 'seattle', name: 'Seattle', country: 'United States', state: 'Washington', timeZone: 'America/Los_Angeles', latitude: 47.6062, longitude: -122.3321 },
  { slug: 'napa', name: 'Napa', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 38.2975, longitude: -122.2869 },
  { slug: 'carmel', name: 'Carmel-by-the-Sea', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 36.5552, longitude: -121.9233 },
  { slug: 'monterey', name: 'Monterey', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 36.6002, longitude: -121.8947 },
  { slug: 'san-jose', name: 'San Jose', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 37.3382, longitude: -121.8863 },
  { slug: 'sacramento', name: 'Sacramento', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 38.5816, longitude: -121.4944 },
  { slug: 'bend', name: 'Bend', country: 'United States', state: 'Oregon', timeZone: 'America/Los_Angeles', latitude: 44.0582, longitude: -121.3153 },
  { slug: 'san-luis-obispo', name: 'San Luis Obispo', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 35.2828, longitude: -120.6596 },
  { slug: 'lake-tahoe', name: 'Lake Tahoe', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 39.0968, longitude: -120.0324 },
  { slug: 'santa-barbara', name: 'Santa Barbara', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 34.4208, longitude: -119.6982 },
  { slug: 'los-angeles', name: 'Los Angeles', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 34.0522, longitude: -118.2437 },
  { slug: 'san-diego', name: 'San Diego', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 32.7157, longitude: -117.1611 },
  { slug: 'palm-springs', name: 'Palm Springs', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 33.8303, longitude: -116.5453 },
  { slug: 'joshua-tree', name: 'Joshua Tree', country: 'United States', state: 'California', timeZone: 'America/Los_Angeles', latitude: 34.1347, longitude: -116.3131 },
  { slug: 'banff', name: 'Banff', country: 'Canada', state: 'Alberta', timeZone: 'America/Edmonton', latitude: 51.1784, longitude: -115.5708 },
  { slug: 'las-vegas', name: 'Las Vegas', country: 'United States', state: 'Nevada', timeZone: 'America/Los_Angeles', latitude: 36.1699, longitude: -115.1398 },
  { slug: 'sun-valley', name: 'Sun Valley', country: 'United States', state: 'Idaho', timeZone: 'America/Boise', latitude: 43.6971, longitude: -114.3514 },
  { slug: 'calgary', name: 'Calgary', country: 'Canada', state: 'Alberta', timeZone: 'America/Edmonton', latitude: 51.0447, longitude: -114.0719 },
  { slug: 'missoula', name: 'Missoula', country: 'United States', state: 'Montana', timeZone: 'America/Denver', latitude: 46.8721, longitude: -113.994 },
  { slug: 'edmonton', name: 'Edmonton', country: 'Canada', state: 'Alberta', timeZone: 'America/Edmonton', latitude: 53.5461, longitude: -113.4938 },
  { slug: 'phoenix', name: 'Phoenix', country: 'United States', state: 'Arizona', timeZone: 'America/Phoenix', latitude: 33.4484, longitude: -112.074 },
  { slug: 'scottsdale', name: 'Scottsdale', country: 'United States', state: 'Arizona', timeZone: 'America/Phoenix', latitude: 33.4942, longitude: -111.9261 },
  { slug: 'salt-lake-city', name: 'Salt Lake City', country: 'United States', state: 'Utah', timeZone: 'America/Denver', latitude: 40.7608, longitude: -111.891 },
  { slug: 'sedona', name: 'Sedona', country: 'United States', state: 'Arizona', timeZone: 'America/Phoenix', latitude: 34.8697, longitude: -111.761 },
  { slug: 'flagstaff', name: 'Flagstaff', country: 'United States', state: 'Arizona', timeZone: 'America/Phoenix', latitude: 35.1983, longitude: -111.6513 },
  { slug: 'park-city', name: 'Park City', country: 'United States', state: 'Utah', timeZone: 'America/Denver', latitude: 40.6461, longitude: -111.498 },
  { slug: 'bozeman', name: 'Bozeman', country: 'United States', state: 'Montana', timeZone: 'America/Denver', latitude: 45.677, longitude: -111.0429 },
  { slug: 'tucson', name: 'Tucson', country: 'United States', state: 'Arizona', timeZone: 'America/Phoenix', latitude: 32.2226, longitude: -110.9747 },
  { slug: 'jackson-hole', name: 'Jackson Hole', country: 'United States', state: 'Wyoming', timeZone: 'America/Denver', latitude: 43.4799, longitude: -110.7624 },
  { slug: 'cabo-san-lucas', name: 'Cabo San Lucas', country: 'Mexico', state: 'Baja California Sur', timeZone: 'America/Mazatlan', latitude: 22.8905, longitude: -109.9167 },
  { slug: 'telluride', name: 'Telluride', country: 'United States', state: 'Colorado', timeZone: 'America/Denver', latitude: 37.9375, longitude: -107.8123 },
  { slug: 'aspen', name: 'Aspen', country: 'United States', state: 'Colorado', timeZone: 'America/Denver', latitude: 39.1911, longitude: -106.8175 },
  { slug: 'saskatoon', name: 'Saskatoon', country: 'Canada', state: 'Saskatchewan', timeZone: 'America/Regina', latitude: 52.1332, longitude: -106.67 },
  { slug: 'albuquerque', name: 'Albuquerque', country: 'United States', state: 'New Mexico', timeZone: 'America/Denver', latitude: 35.0844, longitude: -106.6504 },
  { slug: 'el-paso', name: 'El Paso', country: 'United States', state: 'Texas', timeZone: 'America/Denver', latitude: 31.7619, longitude: -106.485 },
  { slug: 'vail', name: 'Vail', country: 'United States', state: 'Colorado', timeZone: 'America/Denver', latitude: 39.6403, longitude: -106.3742 },
  { slug: 'breckenridge', name: 'Breckenridge', country: 'United States', state: 'Colorado', timeZone: 'America/Denver', latitude: 39.4817, longitude: -106.0384 },
  { slug: 'santa-fe', name: 'Santa Fe', country: 'United States', state: 'New Mexico', timeZone: 'America/Denver', latitude: 35.687, longitude: -105.9378 },
  { slug: 'puerto-vallarta', name: 'Puerto Vallarta', country: 'Mexico', state: 'Jalisco', timeZone: 'America/Mexico_City', latitude: 20.6534, longitude: -105.2253 },
  { slug: 'denver', name: 'Denver', country: 'United States', state: 'Colorado', timeZone: 'America/Denver', latitude: 39.7392, longitude: -104.9903 },
  { slug: 'guadalajara', name: 'Guadalajara', country: 'Mexico', state: 'Jalisco', timeZone: 'America/Mexico_City', latitude: 20.6597, longitude: -103.3496 },
  { slug: 'rapid-city', name: 'Rapid City', country: 'United States', state: 'South Dakota', timeZone: 'America/Denver', latitude: 44.0805, longitude: -103.231 },
  { slug: 'san-miguel-de-allende', name: 'San Miguel de Allende', country: 'Mexico', state: 'Guanajuato', timeZone: 'America/Mexico_City', latitude: 20.9144, longitude: -100.7436 },
  { slug: 'monterrey', name: 'Monterrey', country: 'Mexico', state: 'Nuevo León', timeZone: 'America/Monterrey', latitude: 25.6866, longitude: -100.3161 },
  { slug: 'mexico-city', name: 'Mexico City', country: 'Mexico', state: 'Mexico City', timeZone: 'America/Mexico_City', latitude: 19.4326, longitude: -99.1332 },
  { slug: 'san-antonio', name: 'San Antonio', country: 'United States', state: 'Texas', timeZone: 'America/Chicago', latitude: 29.4241, longitude: -98.4936 },
  { slug: 'austin', name: 'Austin', country: 'United States', state: 'Texas', timeZone: 'America/Chicago', latitude: 30.2672, longitude: -97.7431 },
  { slug: 'oklahoma-city', name: 'Oklahoma City', country: 'United States', state: 'Oklahoma', timeZone: 'America/Chicago', latitude: 35.4676, longitude: -97.5164 },
  { slug: 'fort-worth', name: 'Fort Worth', country: 'United States', state: 'Texas', timeZone: 'America/Chicago', latitude: 32.7555, longitude: -97.3308 },
  { slug: 'winnipeg', name: 'Winnipeg', country: 'Canada', state: 'Manitoba', timeZone: 'America/Winnipeg', latitude: 49.8951, longitude: -97.1384 },
  { slug: 'dallas', name: 'Dallas', country: 'United States', state: 'Texas', timeZone: 'America/Chicago', latitude: 32.7767, longitude: -96.797 },
  { slug: 'oaxaca', name: 'Oaxaca', country: 'Mexico', state: 'Oaxaca', timeZone: 'America/Mexico_City', latitude: 17.0732, longitude: -96.7266 },
  { slug: 'omaha', name: 'Omaha', country: 'United States', state: 'Nebraska', timeZone: 'America/Chicago', latitude: 41.2565, longitude: -95.9345 },
  { slug: 'houston', name: 'Houston', country: 'United States', state: 'Texas', timeZone: 'America/Chicago', latitude: 29.7604, longitude: -95.3698 },
  { slug: 'galveston', name: 'Galveston', country: 'United States', state: 'Texas', timeZone: 'America/Chicago', latitude: 29.3013, longitude: -94.7977 },
  { slug: 'kansas-city', name: 'Kansas City', country: 'United States', state: 'Missouri', timeZone: 'America/Chicago', latitude: 39.0997, longitude: -94.5786 },
  { slug: 'bentonville', name: 'Bentonville', country: 'United States', state: 'Arkansas', timeZone: 'America/Chicago', latitude: 36.3729, longitude: -94.2088 },
  { slug: 'minneapolis', name: 'Minneapolis', country: 'United States', state: 'Minnesota', timeZone: 'America/Chicago', latitude: 44.9778, longitude: -93.265 },
  { slug: 'st-louis', name: 'St. Louis', country: 'United States', state: 'Missouri', timeZone: 'America/Chicago', latitude: 38.627, longitude: -90.1994 },
  { slug: 'new-orleans', name: 'New Orleans', country: 'United States', state: 'Louisiana', timeZone: 'America/Chicago', latitude: 29.9511, longitude: -90.0715 },
  { slug: 'memphis', name: 'Memphis', country: 'United States', state: 'Tennessee', timeZone: 'America/Chicago', latitude: 35.1495, longitude: -90.049 },
  { slug: 'madison', name: 'Madison', country: 'United States', state: 'Wisconsin', timeZone: 'America/Chicago', latitude: 43.0731, longitude: -89.4012 },
  { slug: 'biloxi', name: 'Biloxi', country: 'United States', state: 'Mississippi', timeZone: 'America/Chicago', latitude: 30.396, longitude: -88.8853 },
  { slug: 'milwaukee', name: 'Milwaukee', country: 'United States', state: 'Wisconsin', timeZone: 'America/Chicago', latitude: 43.0389, longitude: -87.9065 },
  { slug: 'chicago', name: 'Chicago', country: 'United States', state: 'Illinois', timeZone: 'America/Chicago', latitude: 41.8781, longitude: -87.6298 },
  { slug: 'tulum', name: 'Tulum', country: 'Mexico', state: 'Quintana Roo', timeZone: 'America/Cancun', latitude: 20.2114, longitude: -87.4654 },
  { slug: 'playa-del-carmen', name: 'Playa del Carmen', country: 'Mexico', state: 'Quintana Roo', timeZone: 'America/Cancun', latitude: 20.6296, longitude: -87.0739 },
  { slug: 'cancun', name: 'Cancún', country: 'Mexico', state: 'Quintana Roo', timeZone: 'America/Cancun', latitude: 21.1619, longitude: -86.8515 },
  { slug: 'birmingham', name: 'Birmingham', country: 'United States', state: 'Alabama', timeZone: 'America/Chicago', latitude: 33.5207, longitude: -86.8025 },
  { slug: 'nashville', name: 'Nashville', country: 'United States', state: 'Tennessee', timeZone: 'America/Chicago', latitude: 36.1627, longitude: -86.7816 },
  { slug: 'destin', name: 'Destin', country: 'United States', state: 'Florida', timeZone: 'America/Chicago', latitude: 30.3935, longitude: -86.4958 },
  { slug: 'indianapolis', name: 'Indianapolis', country: 'United States', state: 'Indiana', timeZone: 'America/Indiana/Indianapolis', latitude: 39.7684, longitude: -86.1581 },
  { slug: 'louisville', name: 'Louisville', country: 'United States', state: 'Kentucky', timeZone: 'America/New_York', latitude: 38.2527, longitude: -85.7585 },
  { slug: 'chattanooga', name: 'Chattanooga', country: 'United States', state: 'Tennessee', timeZone: 'America/New_York', latitude: 35.0456, longitude: -85.3097 },
  { slug: 'cincinnati', name: 'Cincinnati', country: 'United States', state: 'Ohio', timeZone: 'America/New_York', latitude: 39.1031, longitude: -84.512 },
  { slug: 'lexington', name: 'Lexington', country: 'United States', state: 'Kentucky', timeZone: 'America/New_York', latitude: 38.0406, longitude: -84.5037 },
  { slug: 'atlanta', name: 'Atlanta', country: 'United States', state: 'Georgia', timeZone: 'America/New_York', latitude: 33.749, longitude: -84.388 },
  { slug: 'san-jose-cr', name: 'San José, CR', country: 'Costa Rica', state: 'Costa Rica', timeZone: 'America/Costa_Rica', latitude: 9.9281, longitude: -84.0907 },
  { slug: 'knoxville', name: 'Knoxville', country: 'United States', state: 'Tennessee', timeZone: 'America/New_York', latitude: 35.9606, longitude: -83.9207 },
  { slug: 'detroit', name: 'Detroit', country: 'United States', state: 'Michigan', timeZone: 'America/Detroit', latitude: 42.3314, longitude: -83.0458 },
  { slug: 'columbus', name: 'Columbus', country: 'United States', state: 'Ohio', timeZone: 'America/New_York', latitude: 39.9612, longitude: -82.9988 },
  { slug: 'st-petersburg', name: 'St. Petersburg', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 27.7676, longitude: -82.6403 },
  { slug: 'asheville', name: 'Asheville', country: 'United States', state: 'North Carolina', timeZone: 'America/New_York', latitude: 35.5951, longitude: -82.5515 },
  { slug: 'sarasota', name: 'Sarasota', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 27.3364, longitude: -82.5307 },
  { slug: 'greenville', name: 'Greenville', country: 'United States', state: 'South Carolina', timeZone: 'America/New_York', latitude: 34.8526, longitude: -82.394 },
  { slug: 'naples-fl', name: 'Naples, FL', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 26.142, longitude: -81.7948 },
  { slug: 'key-west', name: 'Key West', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 24.5551, longitude: -81.78 },
  { slug: 'cleveland', name: 'Cleveland', country: 'United States', state: 'Ohio', timeZone: 'America/New_York', latitude: 41.4993, longitude: -81.6944 },
  { slug: 'jacksonville', name: 'Jacksonville', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 30.3322, longitude: -81.6557 },
  { slug: 'orlando', name: 'Orlando', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 28.5383, longitude: -81.3792 },
  { slug: 'st-augustine', name: 'St. Augustine', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 29.9012, longitude: -81.3124 },
  { slug: 'savannah', name: 'Savannah', country: 'United States', state: 'Georgia', timeZone: 'America/New_York', latitude: 32.0809, longitude: -81.0998 },
  { slug: 'charlotte', name: 'Charlotte', country: 'United States', state: 'North Carolina', timeZone: 'America/New_York', latitude: 35.2271, longitude: -80.8431 },
  { slug: 'hilton-head', name: 'Hilton Head', country: 'United States', state: 'South Carolina', timeZone: 'America/New_York', latitude: 32.2163, longitude: -80.7526 },
  { slug: 'miami', name: 'Miami', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 25.7617, longitude: -80.1918 },
  { slug: 'fort-lauderdale', name: 'Fort Lauderdale', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 26.1224, longitude: -80.1373 },
  { slug: 'palm-beach', name: 'Palm Beach', country: 'United States', state: 'Florida', timeZone: 'America/New_York', latitude: 26.7056, longitude: -80.0364 },
  { slug: 'pittsburgh', name: 'Pittsburgh', country: 'United States', state: 'Pennsylvania', timeZone: 'America/New_York', latitude: 40.4406, longitude: -79.9959 },
  { slug: 'charleston', name: 'Charleston', country: 'United States', state: 'South Carolina', timeZone: 'America/New_York', latitude: 32.7765, longitude: -79.9311 },
  { slug: 'hamilton', name: 'Hamilton', country: 'Canada', state: 'Ontario', timeZone: 'America/Toronto', latitude: 43.2557, longitude: -79.8711 },
  { slug: 'panama-city', name: 'Panama City', country: 'Panama', state: 'Panama', timeZone: 'America/Panama', latitude: 8.9824, longitude: -79.5199 },
  { slug: 'toronto', name: 'Toronto', country: 'Canada', state: 'Ontario', timeZone: 'America/Toronto', latitude: 43.6532, longitude: -79.3832 },
  { slug: 'durham', name: 'Durham', country: 'United States', state: 'North Carolina', timeZone: 'America/New_York', latitude: 35.994, longitude: -78.8986 },
  { slug: 'buffalo', name: 'Buffalo', country: 'United States', state: 'New York', timeZone: 'America/New_York', latitude: 42.8864, longitude: -78.8784 },
  { slug: 'raleigh', name: 'Raleigh', country: 'United States', state: 'North Carolina', timeZone: 'America/New_York', latitude: 35.7796, longitude: -78.6382 },
  { slug: 'charlottesville', name: 'Charlottesville', country: 'United States', state: 'Virginia', timeZone: 'America/New_York', latitude: 38.0293, longitude: -78.4767 },
  { slug: 'quito', name: 'Quito', country: 'Ecuador', state: 'Ecuador', timeZone: 'America/Guayaquil', latitude: -0.1807, longitude: -78.4678 },
  { slug: 'wilmington', name: 'Wilmington', country: 'United States', state: 'North Carolina', timeZone: 'America/New_York', latitude: 34.2257, longitude: -77.9447 },
  { slug: 'richmond', name: 'Richmond', country: 'United States', state: 'Virginia', timeZone: 'America/New_York', latitude: 37.5407, longitude: -77.436 },
  { slug: 'lima', name: 'Lima', country: 'Peru', state: 'Peru', timeZone: 'America/Lima', latitude: -12.0464, longitude: -77.0428 },
  { slug: 'washington-dc', name: 'Washington, DC', country: 'United States', state: 'District of Columbia', timeZone: 'America/New_York', latitude: 38.9072, longitude: -77.0369 },
  { slug: 'baltimore', name: 'Baltimore', country: 'United States', state: 'Maryland', timeZone: 'America/New_York', latitude: 39.2904, longitude: -76.6122 },
  { slug: 'annapolis', name: 'Annapolis', country: 'United States', state: 'Maryland', timeZone: 'America/New_York', latitude: 38.9784, longitude: -76.4922 },
  { slug: 'ottawa', name: 'Ottawa', country: 'Canada', state: 'Ontario', timeZone: 'America/Toronto', latitude: 45.4215, longitude: -75.6972 },
  { slug: 'medellin', name: 'Medellín', country: 'Colombia', state: 'Colombia', timeZone: 'America/Bogota', latitude: 6.2442, longitude: -75.5636 },
  { slug: 'cartagena', name: 'Cartagena', country: 'Colombia', state: 'Colombia', timeZone: 'America/Bogota', latitude: 10.391, longitude: -75.4794 },
  { slug: 'philadelphia', name: 'Philadelphia', country: 'United States', state: 'Pennsylvania', timeZone: 'America/New_York', latitude: 39.9526, longitude: -75.1652 },
  { slug: 'bogota', name: 'Bogotá', country: 'Colombia', state: 'Colombia', timeZone: 'America/Bogota', latitude: 4.711, longitude: -74.0721 },
  { slug: 'new-york', name: 'New York', country: 'United States', state: 'New York', timeZone: 'America/New_York', latitude: 40.7128, longitude: -74.006 },
  { slug: 'hudson', name: 'Hudson', country: 'United States', state: 'New York', timeZone: 'America/New_York', latitude: 42.2529, longitude: -73.791 },
  { slug: 'saratoga-springs', name: 'Saratoga Springs', country: 'United States', state: 'New York', timeZone: 'America/New_York', latitude: 43.0831, longitude: -73.7846 },
  { slug: 'montreal', name: 'Montréal', country: 'Canada', state: 'Quebec', timeZone: 'America/Toronto', latitude: 45.5019, longitude: -73.5674 },
  { slug: 'burlington', name: 'Burlington', country: 'United States', state: 'Vermont', timeZone: 'America/New_York', latitude: 44.4759, longitude: -73.2121 },
  { slug: 'stowe', name: 'Stowe', country: 'United States', state: 'Vermont', timeZone: 'America/New_York', latitude: 44.4654, longitude: -72.6874 },
  { slug: 'cusco', name: 'Cusco', country: 'Peru', state: 'Peru', timeZone: 'America/Lima', latitude: -13.5319, longitude: -71.9675 },
  { slug: 'providence', name: 'Providence', country: 'United States', state: 'Rhode Island', timeZone: 'America/New_York', latitude: 41.824, longitude: -71.4128 },
  { slug: 'newport', name: 'Newport', country: 'United States', state: 'Rhode Island', timeZone: 'America/New_York', latitude: 41.4901, longitude: -71.3128 },
  { slug: 'quebec-city', name: 'Québec City', country: 'Canada', state: 'Quebec', timeZone: 'America/Toronto', latitude: 46.8139, longitude: -71.208 },
  { slug: 'boston', name: 'Boston', country: 'United States', state: 'Massachusetts', timeZone: 'America/New_York', latitude: 42.3601, longitude: -71.0589 },
  { slug: 'santiago', name: 'Santiago', country: 'Chile', state: 'Chile', timeZone: 'America/Santiago', latitude: -33.4489, longitude: -70.6693 },
  { slug: 'marthas-vineyard', name: "Martha's Vineyard", country: 'United States', state: 'Massachusetts', timeZone: 'America/New_York', latitude: 41.3805, longitude: -70.6135 },
  { slug: 'kennebunkport', name: 'Kennebunkport', country: 'United States', state: 'Maine', timeZone: 'America/New_York', latitude: 43.3618, longitude: -70.4767 },
  { slug: 'cape-cod', name: 'Cape Cod', country: 'United States', state: 'Massachusetts', timeZone: 'America/New_York', latitude: 41.6688, longitude: -70.2962 },
  { slug: 'portland-me', name: 'Portland, ME', country: 'United States', state: 'Maine', timeZone: 'America/New_York', latitude: 43.6591, longitude: -70.2568 },
  { slug: 'nantucket', name: 'Nantucket', country: 'United States', state: 'Massachusetts', timeZone: 'America/New_York', latitude: 41.2835, longitude: -70.0995 },
  { slug: 'mendoza', name: 'Mendoza', country: 'Argentina', state: 'Argentina', timeZone: 'America/Argentina/Mendoza', latitude: -32.8895, longitude: -68.8458 },
  { slug: 'bar-harbor', name: 'Bar Harbor', country: 'United States', state: 'Maine', timeZone: 'America/New_York', latitude: 44.3876, longitude: -68.2039 },
  { slug: 'san-juan', name: 'San Juan', country: 'United States', state: 'Puerto Rico', timeZone: 'America/Puerto_Rico', latitude: 18.4655, longitude: -66.1057 },
  { slug: 'halifax', name: 'Halifax', country: 'Canada', state: 'Nova Scotia', timeZone: 'America/Halifax', latitude: 44.6488, longitude: -63.5752 },
  { slug: 'buenos-aires', name: 'Buenos Aires', country: 'Argentina', state: 'Argentina', timeZone: 'America/Argentina/Buenos_Aires', latitude: -34.6037, longitude: -58.3816 },
  { slug: 'montevideo', name: 'Montevideo', country: 'Uruguay', state: 'Uruguay', timeZone: 'America/Montevideo', latitude: -34.9011, longitude: -56.1645 },
  { slug: 'punta-del-este', name: 'Punta del Este', country: 'Uruguay', state: 'Uruguay', timeZone: 'America/Montevideo', latitude: -34.9667, longitude: -54.9338 },
  { slug: 'st-johns', name: "St. John's", country: 'Canada', state: 'Newfoundland and Labrador', timeZone: 'America/St_Johns', latitude: 47.5615, longitude: -52.7126 },
  { slug: 'sao-paulo', name: 'São Paulo', country: 'Brazil', state: 'Brazil', timeZone: 'America/Sao_Paulo', latitude: -23.5505, longitude: -46.6333 },
  { slug: 'rio-de-janeiro', name: 'Rio de Janeiro', country: 'Brazil', state: 'Brazil', timeZone: 'America/Sao_Paulo', latitude: -22.9068, longitude: -43.1729 },
  { slug: 'reykjavik', name: 'Reykjavík', country: 'Iceland', state: 'Iceland', timeZone: 'Atlantic/Reykjavik', latitude: 64.1466, longitude: -21.9426 },
  { slug: 'lisbon', name: 'Lisbon', country: 'Portugal', state: 'Portugal', timeZone: 'Europe/Lisbon', latitude: 38.7223, longitude: -9.1393 },
  { slug: 'galway', name: 'Galway', country: 'Ireland', state: 'Ireland', timeZone: 'Europe/Dublin', latitude: 53.2707, longitude: -9.0568 },
  { slug: 'porto', name: 'Porto', country: 'Portugal', state: 'Portugal', timeZone: 'Europe/Lisbon', latitude: 41.1579, longitude: -8.6291 },
  { slug: 'cork', name: 'Cork', country: 'Ireland', state: 'Ireland', timeZone: 'Europe/Dublin', latitude: 51.8985, longitude: -8.4756 },
  { slug: 'marrakech', name: 'Marrakech', country: 'Morocco', state: 'Morocco', timeZone: 'Africa/Casablanca', latitude: 31.6295, longitude: -7.9811 },
  { slug: 'dublin', name: 'Dublin', country: 'Ireland', state: 'Ireland', timeZone: 'Europe/Dublin', latitude: 53.3498, longitude: -6.2603 },
  { slug: 'seville', name: 'Seville', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 37.3891, longitude: -5.9845 },
  { slug: 'belfast', name: 'Belfast', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 54.5973, longitude: -5.9301 },
  { slug: 'malaga', name: 'Málaga', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 36.7213, longitude: -4.4214 },
  { slug: 'madrid', name: 'Madrid', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 40.4168, longitude: -3.7038 },
  { slug: 'granada', name: 'Granada', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 37.1773, longitude: -3.5986 },
  { slug: 'edinburgh', name: 'Edinburgh', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 55.9533, longitude: -3.1883 },
  { slug: 'bilbao', name: 'Bilbao', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 43.263, longitude: -2.935 },
  { slug: 'bath', name: 'Bath', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 51.3758, longitude: -2.359 },
  { slug: 'manchester', name: 'Manchester', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 53.4808, longitude: -2.2426 },
  { slug: 'san-sebastian', name: 'San Sebastián', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 43.3183, longitude: -1.9812 },
  { slug: 'oxford', name: 'Oxford', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 51.752, longitude: -1.2577 },
  { slug: 'york', name: 'York', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 53.9591, longitude: -1.0873 },
  { slug: 'bordeaux', name: 'Bordeaux', country: 'France', state: 'France', timeZone: 'Europe/Paris', latitude: 44.8378, longitude: -0.5792 },
  { slug: 'valencia', name: 'Valencia', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 39.4699, longitude: -0.3763 },
  { slug: 'london', name: 'London', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 51.5074, longitude: -0.1278 },
  { slug: 'cambridge', name: 'Cambridge', country: 'United Kingdom', state: 'United Kingdom', timeZone: 'Europe/London', latitude: 52.2053, longitude: 0.1218 },
  { slug: 'barcelona', name: 'Barcelona', country: 'Spain', state: 'Spain', timeZone: 'Europe/Madrid', latitude: 41.3874, longitude: 2.1686 },
  { slug: 'paris', name: 'Paris', country: 'France', state: 'France', timeZone: 'Europe/Paris', latitude: 48.8566, longitude: 2.3522 },
  { slug: 'bruges', name: 'Bruges', country: 'Belgium', state: 'Belgium', timeZone: 'Europe/Brussels', latitude: 51.2093, longitude: 3.2247 },
  { slug: 'ghent', name: 'Ghent', country: 'Belgium', state: 'Belgium', timeZone: 'Europe/Brussels', latitude: 51.0543, longitude: 3.7174 },
  { slug: 'brussels', name: 'Brussels', country: 'Belgium', state: 'Belgium', timeZone: 'Europe/Brussels', latitude: 50.8503, longitude: 4.3517 },
  { slug: 'antwerp', name: 'Antwerp', country: 'Belgium', state: 'Belgium', timeZone: 'Europe/Brussels', latitude: 51.2194, longitude: 4.4025 },
  { slug: 'rotterdam', name: 'Rotterdam', country: 'Netherlands', state: 'Netherlands', timeZone: 'Europe/Amsterdam', latitude: 51.9244, longitude: 4.4777 },
  { slug: 'lyon', name: 'Lyon', country: 'France', state: 'France', timeZone: 'Europe/Paris', latitude: 45.764, longitude: 4.8357 },
  { slug: 'amsterdam', name: 'Amsterdam', country: 'Netherlands', state: 'Netherlands', timeZone: 'Europe/Amsterdam', latitude: 52.3676, longitude: 4.9041 },
  { slug: 'marseille', name: 'Marseille', country: 'France', state: 'France', timeZone: 'Europe/Paris', latitude: 43.2965, longitude: 5.3698 },
  { slug: 'geneva', name: 'Geneva', country: 'Switzerland', state: 'Switzerland', timeZone: 'Europe/Zurich', latitude: 46.2044, longitude: 6.1432 },
  { slug: 'cologne', name: 'Cologne', country: 'Germany', state: 'Germany', timeZone: 'Europe/Berlin', latitude: 50.9375, longitude: 6.9603 },
  { slug: 'nice', name: 'Nice', country: 'France', state: 'France', timeZone: 'Europe/Paris', latitude: 43.7102, longitude: 7.262 },
  { slug: 'turin', name: 'Turin', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 45.0703, longitude: 7.6869 },
  { slug: 'strasbourg', name: 'Strasbourg', country: 'France', state: 'France', timeZone: 'Europe/Paris', latitude: 48.5734, longitude: 7.7521 },
  { slug: 'zurich', name: 'Zurich', country: 'Switzerland', state: 'Switzerland', timeZone: 'Europe/Zurich', latitude: 47.3769, longitude: 8.5417 },
  { slug: 'frankfurt', name: 'Frankfurt', country: 'Germany', state: 'Germany', timeZone: 'Europe/Berlin', latitude: 50.1109, longitude: 8.6821 },
  { slug: 'milan', name: 'Milan', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 45.4642, longitude: 9.19 },
  { slug: 'hamburg', name: 'Hamburg', country: 'Germany', state: 'Germany', timeZone: 'Europe/Berlin', latitude: 53.5511, longitude: 9.9937 },
  { slug: 'oslo', name: 'Oslo', country: 'Norway', state: 'Norway', timeZone: 'Europe/Oslo', latitude: 59.9139, longitude: 10.7522 },
  { slug: 'verona', name: 'Verona', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 45.4384, longitude: 10.9916 },
  { slug: 'florence', name: 'Florence', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 43.7696, longitude: 11.2558 },
  { slug: 'bologna', name: 'Bologna', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 44.4949, longitude: 11.3426 },
  { slug: 'munich', name: 'Munich', country: 'Germany', state: 'Germany', timeZone: 'Europe/Berlin', latitude: 48.1351, longitude: 11.582 },
  { slug: 'gothenburg', name: 'Gothenburg', country: 'Sweden', state: 'Sweden', timeZone: 'Europe/Stockholm', latitude: 57.7089, longitude: 11.9746 },
  { slug: 'venice', name: 'Venice', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 45.4408, longitude: 12.3155 },
  { slug: 'rome', name: 'Rome', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 41.9028, longitude: 12.4964 },
  { slug: 'copenhagen', name: 'Copenhagen', country: 'Denmark', state: 'Denmark', timeZone: 'Europe/Copenhagen', latitude: 55.6761, longitude: 12.5683 },
  { slug: 'salzburg', name: 'Salzburg', country: 'Austria', state: 'Austria', timeZone: 'Europe/Vienna', latitude: 47.8095, longitude: 13.055 },
  { slug: 'palermo', name: 'Palermo', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 38.1157, longitude: 13.3615 },
  { slug: 'berlin', name: 'Berlin', country: 'Germany', state: 'Germany', timeZone: 'Europe/Berlin', latitude: 52.52, longitude: 13.405 },
  { slug: 'naples', name: 'Naples', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 40.8518, longitude: 14.2681 },
  { slug: 'prague', name: 'Prague', country: 'Czechia', state: 'Czechia', timeZone: 'Europe/Prague', latitude: 50.0755, longitude: 14.4378 },
  { slug: 'ljubljana', name: 'Ljubljana', country: 'Slovenia', state: 'Slovenia', timeZone: 'Europe/Ljubljana', latitude: 46.0569, longitude: 14.5058 },
  { slug: 'amalfi', name: 'Amalfi', country: 'Italy', state: 'Italy', timeZone: 'Europe/Rome', latitude: 40.634, longitude: 14.6027 },
  { slug: 'vienna', name: 'Vienna', country: 'Austria', state: 'Austria', timeZone: 'Europe/Vienna', latitude: 48.2082, longitude: 16.3738 },
  { slug: 'split', name: 'Split', country: 'Croatia', state: 'Croatia', timeZone: 'Europe/Zagreb', latitude: 43.5081, longitude: 16.4402 },
  { slug: 'stockholm', name: 'Stockholm', country: 'Sweden', state: 'Sweden', timeZone: 'Europe/Stockholm', latitude: 59.3293, longitude: 18.0686 },
  { slug: 'dubrovnik', name: 'Dubrovnik', country: 'Croatia', state: 'Croatia', timeZone: 'Europe/Zagreb', latitude: 42.6507, longitude: 18.0944 },
  { slug: 'cape-town', name: 'Cape Town', country: 'South Africa', state: 'South Africa', timeZone: 'Africa/Johannesburg', latitude: -33.9249, longitude: 18.4241 },
  { slug: 'budapest', name: 'Budapest', country: 'Hungary', state: 'Hungary', timeZone: 'Europe/Budapest', latitude: 47.4979, longitude: 19.0402 },
  { slug: 'krakow', name: 'Kraków', country: 'Poland', state: 'Poland', timeZone: 'Europe/Warsaw', latitude: 50.0647, longitude: 19.945 },
  { slug: 'warsaw', name: 'Warsaw', country: 'Poland', state: 'Poland', timeZone: 'Europe/Warsaw', latitude: 52.2297, longitude: 21.0122 },
  { slug: 'athens', name: 'Athens', country: 'Greece', state: 'Greece', timeZone: 'Europe/Athens', latitude: 37.9838, longitude: 23.7275 },
  { slug: 'riga', name: 'Riga', country: 'Latvia', state: 'Latvia', timeZone: 'Europe/Riga', latitude: 56.9496, longitude: 24.1052 },
  { slug: 'tallinn', name: 'Tallinn', country: 'Estonia', state: 'Estonia', timeZone: 'Europe/Tallinn', latitude: 59.437, longitude: 24.7536 },
  { slug: 'helsinki', name: 'Helsinki', country: 'Finland', state: 'Finland', timeZone: 'Europe/Helsinki', latitude: 60.1699, longitude: 24.9384 },
  { slug: 'santorini', name: 'Santorini', country: 'Greece', state: 'Greece', timeZone: 'Europe/Athens', latitude: 36.3932, longitude: 25.4615 },
  { slug: 'johannesburg', name: 'Johannesburg', country: 'South Africa', state: 'South Africa', timeZone: 'Africa/Johannesburg', latitude: -26.2041, longitude: 28.0473 },
  { slug: 'istanbul', name: 'Istanbul', country: 'Türkiye', state: 'Türkiye', timeZone: 'Europe/Istanbul', latitude: 41.0082, longitude: 28.9784 },
  { slug: 'cairo', name: 'Cairo', country: 'Egypt', state: 'Egypt', timeZone: 'Africa/Cairo', latitude: 30.0444, longitude: 31.2357 },
  { slug: 'doha', name: 'Doha', country: 'Qatar', state: 'Qatar', timeZone: 'Asia/Qatar', latitude: 25.2854, longitude: 51.531 },
  { slug: 'abu-dhabi', name: 'Abu Dhabi', country: 'United Arab Emirates', state: 'United Arab Emirates', timeZone: 'Asia/Dubai', latitude: 24.4539, longitude: 54.3773 },
  { slug: 'dubai', name: 'Dubai', country: 'United Arab Emirates', state: 'United Arab Emirates', timeZone: 'Asia/Dubai', latitude: 25.2048, longitude: 55.2708 },
  { slug: 'muscat', name: 'Muscat', country: 'Oman', state: 'Oman', timeZone: 'Asia/Muscat', latitude: 23.588, longitude: 58.3829 },
  { slug: 'mumbai', name: 'Mumbai', country: 'India', state: 'India', timeZone: 'Asia/Kolkata', latitude: 19.076, longitude: 72.8777 },
  { slug: 'new-delhi', name: 'New Delhi', country: 'India', state: 'India', timeZone: 'Asia/Kolkata', latitude: 28.6139, longitude: 77.209 },
  { slug: 'colombo', name: 'Colombo', country: 'Sri Lanka', state: 'Sri Lanka', timeZone: 'Asia/Colombo', latitude: 6.9271, longitude: 79.8612 },
  { slug: 'kathmandu', name: 'Kathmandu', country: 'Nepal', state: 'Nepal', timeZone: 'Asia/Kathmandu', latitude: 27.7172, longitude: 85.324 },
  { slug: 'phuket', name: 'Phuket', country: 'Thailand', state: 'Thailand', timeZone: 'Asia/Bangkok', latitude: 7.8804, longitude: 98.3923 },
  { slug: 'chiang-mai', name: 'Chiang Mai', country: 'Thailand', state: 'Thailand', timeZone: 'Asia/Bangkok', latitude: 18.7883, longitude: 98.9853 },
  { slug: 'penang', name: 'Penang', country: 'Malaysia', state: 'Malaysia', timeZone: 'Asia/Kuala_Lumpur', latitude: 5.4141, longitude: 100.3327 },
  { slug: 'bangkok', name: 'Bangkok', country: 'Thailand', state: 'Thailand', timeZone: 'Asia/Bangkok', latitude: 13.7563, longitude: 100.5018 },
  { slug: 'kuala-lumpur', name: 'Kuala Lumpur', country: 'Malaysia', state: 'Malaysia', timeZone: 'Asia/Kuala_Lumpur', latitude: 3.139, longitude: 101.6869 },
  { slug: 'luang-prabang', name: 'Luang Prabang', country: 'Laos', state: 'Laos', timeZone: 'Asia/Vientiane', latitude: 19.8833, longitude: 102.1347 },
  { slug: 'kunming', name: 'Kunming', country: 'China', state: 'Yunnan', timeZone: 'Asia/Shanghai', latitude: 25.0389, longitude: 102.7183 },
  { slug: 'singapore', name: 'Singapore', country: 'Singapore', state: 'Singapore', timeZone: 'Asia/Singapore', latitude: 1.3521, longitude: 103.8198 },
  { slug: 'siem-reap', name: 'Siem Reap', country: 'Cambodia', state: 'Cambodia', timeZone: 'Asia/Phnom_Penh', latitude: 13.3633, longitude: 103.8567 },
  { slug: 'chengdu', name: 'Chengdu', country: 'China', state: 'Sichuan', timeZone: 'Asia/Shanghai', latitude: 30.5728, longitude: 104.0665 },
  { slug: 'hanoi', name: 'Hanoi', country: 'Vietnam', state: 'Vietnam', timeZone: 'Asia/Ho_Chi_Minh', latitude: 21.0278, longitude: 105.8342 },
  { slug: 'chongqing', name: 'Chongqing', country: 'China', state: 'Chongqing', timeZone: 'Asia/Shanghai', latitude: 29.563, longitude: 106.5516 },
  { slug: 'ho-chi-minh-city', name: 'Ho Chi Minh City', country: 'Vietnam', state: 'Vietnam', timeZone: 'Asia/Ho_Chi_Minh', latitude: 10.8231, longitude: 106.6297 },
  { slug: 'jakarta', name: 'Jakarta', country: 'Indonesia', state: 'Indonesia', timeZone: 'Asia/Jakarta', latitude: -6.2088, longitude: 106.8456 },
  { slug: 'xian', name: 'Xi’an', country: 'China', state: 'Shaanxi', timeZone: 'Asia/Shanghai', latitude: 34.3416, longitude: 108.9398 },
  { slug: 'sanya', name: 'Sanya', country: 'China', state: 'Hainan', timeZone: 'Asia/Shanghai', latitude: 18.2528, longitude: 109.5119 },
  { slug: 'haikou', name: 'Haikou', country: 'China', state: 'Hainan', timeZone: 'Asia/Shanghai', latitude: 20.044, longitude: 110.1999 },
  { slug: 'changsha', name: 'Changsha', country: 'China', state: 'Hunan', timeZone: 'Asia/Shanghai', latitude: 28.2282, longitude: 112.9388 },
  { slug: 'foshan', name: 'Foshan', country: 'China', state: 'Guangdong', timeZone: 'Asia/Shanghai', latitude: 23.0215, longitude: 113.1214 },
  { slug: 'guangzhou', name: 'Guangzhou', country: 'China', state: 'Guangdong', timeZone: 'Asia/Shanghai', latitude: 23.1291, longitude: 113.2644 },
  { slug: 'macau', name: 'Macau', country: 'Macau', state: 'Macau', timeZone: 'Asia/Macau', latitude: 22.1987, longitude: 113.5439 },
  { slug: 'zhengzhou', name: 'Zhengzhou', country: 'China', state: 'Henan', timeZone: 'Asia/Shanghai', latitude: 34.7466, longitude: 113.6254 },
  { slug: 'dongguan', name: 'Dongguan', country: 'China', state: 'Guangdong', timeZone: 'Asia/Shanghai', latitude: 23.0207, longitude: 113.7518 },
  { slug: 'shenzhen', name: 'Shenzhen', country: 'China', state: 'Guangdong', timeZone: 'Asia/Shanghai', latitude: 22.5431, longitude: 114.0579 },
  { slug: 'hong-kong', name: 'Hong Kong', country: 'Hong Kong', state: 'Hong Kong', timeZone: 'Asia/Hong_Kong', latitude: 22.3193, longitude: 114.1694 },
  { slug: 'wuhan', name: 'Wuhan', country: 'China', state: 'Hubei', timeZone: 'Asia/Shanghai', latitude: 30.5928, longitude: 114.3055 },
  { slug: 'bali', name: 'Bali', country: 'Indonesia', state: 'Bali', timeZone: 'Asia/Makassar', latitude: -8.4095, longitude: 115.1889 },
  { slug: 'perth', name: 'Perth', country: 'Australia', state: 'Western Australia', timeZone: 'Australia/Perth', latitude: -31.9523, longitude: 115.8613 },
  { slug: 'beijing', name: 'Beijing', country: 'China', state: 'Beijing', timeZone: 'Asia/Shanghai', latitude: 39.9042, longitude: 116.4074 },
  { slug: 'jinan', name: 'Jinan', country: 'China', state: 'Shandong', timeZone: 'Asia/Shanghai', latitude: 36.6512, longitude: 117.1201 },
  { slug: 'hefei', name: 'Hefei', country: 'China', state: 'Anhui', timeZone: 'Asia/Shanghai', latitude: 31.8206, longitude: 117.2272 },
  { slug: 'tianjin', name: 'Tianjin', country: 'China', state: 'Tianjin', timeZone: 'Asia/Shanghai', latitude: 39.3434, longitude: 117.3616 },
  { slug: 'xiamen', name: 'Xiamen', country: 'China', state: 'Fujian', timeZone: 'Asia/Shanghai', latitude: 24.4798, longitude: 118.0894 },
  { slug: 'nanjing', name: 'Nanjing', country: 'China', state: 'Jiangsu', timeZone: 'Asia/Shanghai', latitude: 32.0603, longitude: 118.7969 },
  { slug: 'hangzhou', name: 'Hangzhou', country: 'China', state: 'Zhejiang', timeZone: 'Asia/Shanghai', latitude: 30.2741, longitude: 120.1551 },
  { slug: 'kaohsiung', name: 'Kaohsiung', country: 'Taiwan', state: 'Kaohsiung', timeZone: 'Asia/Taipei', latitude: 22.6273, longitude: 120.3014 },
  { slug: 'qingdao', name: 'Qingdao', country: 'China', state: 'Shandong', timeZone: 'Asia/Shanghai', latitude: 36.0671, longitude: 120.3826 },
  { slug: 'suzhou', name: 'Suzhou', country: 'China', state: 'Jiangsu', timeZone: 'Asia/Shanghai', latitude: 31.2989, longitude: 120.5853 },
  { slug: 'taichung', name: 'Taichung', country: 'Taiwan', state: 'Taichung', timeZone: 'Asia/Taipei', latitude: 24.1477, longitude: 120.6736 },
  { slug: 'manila', name: 'Manila', country: 'Philippines', state: 'Philippines', timeZone: 'Asia/Manila', latitude: 14.5995, longitude: 120.9842 },
  { slug: 'shanghai', name: 'Shanghai', country: 'China', state: 'Shanghai', timeZone: 'Asia/Shanghai', latitude: 31.2304, longitude: 121.4737 },
  { slug: 'ningbo', name: 'Ningbo', country: 'China', state: 'Zhejiang', timeZone: 'Asia/Shanghai', latitude: 29.8683, longitude: 121.544 },
  { slug: 'taipei', name: 'Taipei', country: 'Taiwan', state: 'Taipei', timeZone: 'Asia/Taipei', latitude: 25.0330, longitude: 121.5654 },
  { slug: 'dalian', name: 'Dalian', country: 'China', state: 'Liaoning', timeZone: 'Asia/Shanghai', latitude: 38.914, longitude: 121.6147 },
  { slug: 'shenyang', name: 'Shenyang', country: 'China', state: 'Liaoning', timeZone: 'Asia/Shanghai', latitude: 41.8057, longitude: 123.4315 },
  { slug: 'harbin', name: 'Harbin', country: 'China', state: 'Heilongjiang', timeZone: 'Asia/Shanghai', latitude: 45.8038, longitude: 126.5349 },
  { slug: 'seoul', name: 'Seoul', country: 'South Korea', state: 'Seoul', timeZone: 'Asia/Seoul', latitude: 37.5665, longitude: 126.978 },
  { slug: 'busan', name: 'Busan', country: 'South Korea', state: 'Busan', timeZone: 'Asia/Seoul', latitude: 35.1796, longitude: 129.0756 },
  { slug: 'fukuoka', name: 'Fukuoka', country: 'Japan', state: 'Fukuoka', timeZone: 'Asia/Tokyo', latitude: 33.5902, longitude: 130.4017 },
  { slug: 'osaka', name: 'Osaka', country: 'Japan', state: 'Osaka', timeZone: 'Asia/Tokyo', latitude: 34.6937, longitude: 135.5023 },
  { slug: 'kyoto', name: 'Kyoto', country: 'Japan', state: 'Kyoto', timeZone: 'Asia/Tokyo', latitude: 35.0116, longitude: 135.7681 },
  { slug: 'nara', name: 'Nara', country: 'Japan', state: 'Nara', timeZone: 'Asia/Tokyo', latitude: 34.6851, longitude: 135.8048 },
  { slug: 'nagoya', name: 'Nagoya', country: 'Japan', state: 'Aichi', timeZone: 'Asia/Tokyo', latitude: 35.1815, longitude: 136.9066 },
  { slug: 'adelaide', name: 'Adelaide', country: 'Australia', state: 'South Australia', timeZone: 'Australia/Adelaide', latitude: -34.9285, longitude: 138.6007 },
  { slug: 'tokyo', name: 'Tokyo', country: 'Japan', state: 'Tokyo', timeZone: 'Asia/Tokyo', latitude: 35.6762, longitude: 139.6503 },
  { slug: 'sapporo', name: 'Sapporo', country: 'Japan', state: 'Hokkaido', timeZone: 'Asia/Tokyo', latitude: 43.0618, longitude: 141.3545 },
  { slug: 'melbourne', name: 'Melbourne', country: 'Australia', state: 'Victoria', timeZone: 'Australia/Melbourne', latitude: -37.8136, longitude: 144.9631 },
  { slug: 'cairns', name: 'Cairns', country: 'Australia', state: 'Queensland', timeZone: 'Australia/Brisbane', latitude: -16.9186, longitude: 145.7781 },
  { slug: 'hobart', name: 'Hobart', country: 'Australia', state: 'Tasmania', timeZone: 'Australia/Hobart', latitude: -42.8821, longitude: 147.3272 },
  { slug: 'canberra', name: 'Canberra', country: 'Australia', state: 'Australian Capital Territory', timeZone: 'Australia/Sydney', latitude: -35.2809, longitude: 149.13 },
  { slug: 'sydney', name: 'Sydney', country: 'Australia', state: 'New South Wales', timeZone: 'Australia/Sydney', latitude: -33.8688, longitude: 151.2093 },
  { slug: 'brisbane', name: 'Brisbane', country: 'Australia', state: 'Queensland', timeZone: 'Australia/Brisbane', latitude: -27.4698, longitude: 153.0251 },
  { slug: 'gold-coast', name: 'Gold Coast', country: 'Australia', state: 'Queensland', timeZone: 'Australia/Brisbane', latitude: -28.0167, longitude: 153.4 },
  { slug: 'byron-bay', name: 'Byron Bay', country: 'Australia', state: 'New South Wales', timeZone: 'Australia/Sydney', latitude: -28.6474, longitude: 153.616 },
  { slug: 'queenstown', name: 'Queenstown', country: 'New Zealand', state: 'Otago', timeZone: 'Pacific/Auckland', latitude: -45.0312, longitude: 168.6626 },
  { slug: 'christchurch', name: 'Christchurch', country: 'New Zealand', state: 'Canterbury', timeZone: 'Pacific/Auckland', latitude: -43.5321, longitude: 172.6362 },
  { slug: 'auckland', name: 'Auckland', country: 'New Zealand', state: 'Auckland', timeZone: 'Pacific/Auckland', latitude: -36.8509, longitude: 174.7645 },
  { slug: 'wellington', name: 'Wellington', country: 'New Zealand', state: 'Wellington', timeZone: 'Pacific/Auckland', latitude: -41.2866, longitude: 174.7756 },
] as const;

// Countries follow their westernmost guide city in the west-to-east region list.
export const RESTAURANT_COUNTRIES = [...new Set(RESTAURANT_REGIONS.map((region) => region.country))];

// Only supported city guides are candidates. With no usable location, use San Diego.
export function nearestRestaurantRegion(place: Place | null | undefined) {
  const fallback = RESTAURANT_REGIONS.find((region) => region.slug === 'san-diego')!;
  if (!place || !Number.isFinite(place.latitude) || !Number.isFinite(place.longitude) || Math.abs(place.latitude) > 90 || Math.abs(place.longitude) > 180) return fallback;
  return RESTAURANT_REGIONS.reduce((nearest, region) =>
    distanceKm(place, region) < distanceKm(place, nearest) ? region : nearest,
  );
}

export type Restaurant = {
  id: number;
  title: string;
  name: string;
  description: string;
  day: string;
  dateLabel: string;
  estimated: boolean;
  confirmed: boolean;
  neighborhood: string;
  cuisine: string;
  image: string | null;
  imageNote: string | null;
  address: string;
  priceRange?: string;
  sourceUrl?: string | null;
  kidsFriendly?: boolean;
};

export type OpeningGroup = 'upcoming' | 'new' | null;

// One restaurant inside a food court, shown as a tile under that court's sub-tab. It has no
// pin of its own: its card links to the court's pin.
export type FoodCourtStall = {
  slug: string;
  name: string;
  cuisine: string;
  description: string;
  image: string | null;
  imageCredit: string;
  imageSourceUrl?: string;
  websiteUrl?: string;
  // The label of this stall's own menu in the court's menu profile.
  menuLabel?: string;
};

export type TopRestaurant = {
  pinId: number;
  pinTitle: string;
  slug: string;
  regionSlug: string;
  name: string;
  cuisine: string;
  neighborhood: string;
  address: string;
  description: string;
  recognition: string;
  priceRange: string;
  sourceUrl: string;
  websiteUrl: string;
  checkedAt: string;
  image: string | null;
  imageCredit: string;
  kidsFriendly?: boolean;
  foodTruck?: boolean;
  foodCourt?: boolean;
  stalls?: FoodCourtStall[];
  iconicDish?: string;
};

// Passing an estimated opening date never establishes that a restaurant opened.
// All-day pin dates are calendar days; compare them with the region's local day.
export function openingGroup(restaurant: Pick<Restaurant, 'day' | 'confirmed'>, today: string): OpeningGroup {
  if (restaurant.day > today) return 'upcoming';
  const oldest = new Date(`${today}T00:00:00Z`);
  oldest.setUTCDate(oldest.getUTCDate() - 90);
  if (restaurant.day < oldest.toISOString().slice(0, 10)) return null;
  return restaurant.confirmed ? 'new' : 'upcoming';
}

export function openingDateLabel(day: string, estimated: boolean, reason = ''): string {
  const date = new Date(`${day}T00:00:00Z`);
  if (estimated) {
    if (/early winter/i.test(reason)) return `Early winter ${date.getUTCFullYear()}`;
    if (/early\s+\d{4}/i.test(reason)) return `Early ${date.getUTCFullYear()}`;
    if (/fall/i.test(reason) && !/October/i.test(reason)) return `Fall ${date.getUTCFullYear()}`;
    if (/late.?2026/i.test(reason)) return 'Late 2026';
  }
  return new Intl.DateTimeFormat('en-US', { month: 'short', ...(estimated ? {} : { day: 'numeric' }), year: 'numeric', timeZone: 'UTC' }).format(date);
}