# Stops Kallisto and every service she started.
$names = 'kallisto-body','kallisto','kallisto-brain','kallisto-policy','kallisto-memory',
         'kallisto-cortex','kallisto-gateway','kallisto-hands','kallisto-senses'
# The supervisor first, so it does not restart the services we are stopping.
foreach ($n in $names) { Get-Process -Name $n -ErrorAction SilentlyContinue | Stop-Process -Force }
Write-Host 'Kallisto stopped.'
