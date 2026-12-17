#!/usr/bin/env python3
"""Test script to verify the TCDP management environment."""

import sys
from pathlib import Path

def test_imports():
    """Test that all required packages can be imported."""
    try:
        import fastapi
        import sqlalchemy
        import asyncpg
        import pydantic
        import jwt
        import httpx
        import structlog
        print("✓ All core dependencies imported successfully")
        return True
    except ImportError as e:
        print(f"✗ Failed to import: {e}")
        return False

def test_python_version():
    """Verify Python version is 3.11+."""
    if sys.version_info >= (3, 11):
        print(f"✓ Python version: {sys.version}")
        return True
    else:
        print(f"✗ Python version {sys.version_info.major}.{sys.version_info.minor} is below 3.11")
        return False

if __name__ == "__main__":
    print("Testing TCDP Management Environment...")
    print("-" * 50)
    
    tests = [
        test_python_version,
        test_imports,
    ]
    
    results = [test() for test in tests]
    
    print("-" * 50)
    if all(results):
        print("✓ All tests passed! Environment is ready.")
        sys.exit(0)
    else:
        print("✗ Some tests failed. Check the output above.")
        sys.exit(1)
